//! Frames (`w:framePr`) and floating tables (`w:tblpPr`). A frame text runs
//! beside goes through the same layout as a wrapped picture (`wrap.rs`):
//! its blocks are the "picture", the paragraphs after it run beside. A drop
//! cap is such a frame holding a capital that spans the next paragraph's
//! first lines. A frame text goes on below, or that leaves it no room
//! beside, sits in the flow; one text runs under, or that a header or
//! footer places on the page, is placed over it.

use std::fmt::Write;

use super::Generator;
use super::page::{page_y, place_code};
use super::wrap::Beside;
use crate::markup::pt;
use crate::model::{Block, DropCap, FrameWrap, Paragraph, Placement, PositionFrom, TextFrame};

/// Word runs text beside a frame only where an inch is left for it.
const MIN_BESIDE: f64 = 72.0;

/// Where text goes around a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    /// On one side of it.
    Beside,
    /// Only above and below it.
    Below,
}

/// What writing a frame took up.
#[derive(Debug, Default)]
pub(super) struct Taken {
    /// Blocks after the frame written beside it, and the space after them.
    pub beside: usize,
    pub after: f64,
    /// The frame stands in the flow, between the paragraphs around it.
    pub in_flow: bool,
}

impl Taken {
    fn beside((beside, after): (usize, f64)) -> Self {
        Self {
            beside,
            after,
            in_flow: false,
        }
    }
}

impl Generator<'_> {
    /// Writes a frame found among `blocks` before `rest`; `page_start` when
    /// nothing stands above it on its page.
    pub(super) fn frame(
        &mut self,
        frame: &TextFrame,
        rest: &[Block],
        top_level: bool,
        page_start: bool,
    ) -> Taken {
        match frame.drop_cap {
            Some(DropCap::Drop { lines }) => {
                if let (true, Some(Block::Paragraph(next))) = (top_level, rest.first()) {
                    return Taken::beside(self.drop_cap(frame, next, lines, rest));
                }
            }
            Some(DropCap::Margin) => {
                self.margin_cap(frame);
                return Taken::default();
            }
            None => {}
        }
        match frame.wrap {
            FrameWrap::None => {
                self.overlay_frame(frame);
                return Taken::default();
            }
            FrameWrap::Around if self.in_story() && frame.vertical.from != PositionFrom::Text => {
                if !self.clears_body(frame) {
                    self.unsupported.insert(feature(frame));
                }
                self.overlay_frame(frame);
                return Taken::default();
            }
            FrameWrap::Around if top_level && self.at_foot(frame) => {
                self.foot_frame(frame);
                return Taken::default();
            }
            FrameWrap::Around => {
                let y = self.top_from_text(frame, rest, page_start);
                match (self.room(frame), y) {
                    (Some(Room::Below), Some(y)) => self.block_frame(frame, y),
                    (Some(Room::Beside), Some(y)) if top_level && !starts_with_float(rest) => {
                        let beside = self.beside_frame(frame, y);
                        return Taken::beside(self.wrap_region(&beside, rest, 0, None));
                    }
                    _ => {
                        // Drawn with the text below it.
                        self.unsupported.insert(feature(frame));
                        self.block_frame(frame, 0.0);
                    }
                }
            }
            FrameWrap::NotBeside => {
                let y = self.top_from_text(frame, rest, page_start);
                if y.is_none() {
                    self.approximations.insert("frame-position");
                }
                self.block_frame(frame, y.unwrap_or(0.0));
            }
        }
        Taken {
            in_flow: true,
            ..Taken::default()
        }
    }

    /// Writing a header or footer, outside its tables and text boxes.
    fn in_story(&self) -> bool {
        self.in_story && self.cell_width.is_none()
    }

    /// Where text finds room around the frame; `None` when that is on both
    /// sides, which this layout has no way to fill, or its width is unknown.
    fn room(&self, frame: &TextFrame) -> Option<Room> {
        let x = self.frame_x(frame)?;
        let left = x - frame.gaps.left;
        let right = self.text_width() - x - frame.width? - frame.gaps.right;
        match (left >= MIN_BESIDE, right >= MIN_BESIDE) {
            (true, true) => None,
            (false, false) => Some(Room::Below),
            _ => Some(Room::Beside),
        }
    }

    /// Whether the frame stands on the bottom margin with the text above it.
    fn at_foot(&self, frame: &TextFrame) -> bool {
        frame.vertical.from == PositionFrom::Margin
            && frame.vertical.place == Placement::End
            && self.room(frame) == Some(Room::Below)
    }

    /// The frame's top from the top of the text after it. A place on the
    /// page is known only where the page starts, and followed when no line
    /// of text would fit above the frame.
    fn top_from_text(
        &mut self,
        frame: &TextFrame,
        rest: &[Block],
        page_start: bool,
    ) -> Option<f64> {
        let line = match rest.first() {
            Some(Block::Paragraph(next)) => {
                let (above, below) = self.line_box(next);
                above + below
            }
            _ => 0.0,
        };
        if frame.vertical.from == PositionFrom::Text {
            let y = match frame.vertical.place {
                Placement::Offset(y) => y.max(0.0),
                _ => 0.0,
            };
            if y >= line && y > 0.0 {
                // Word keeps the lines above the frame at full width.
                self.approximations.insert("text-wrap-offset");
            }
            return Some(y);
        }
        if !page_start || matches!(frame.vertical.place, Placement::Center | Placement::End) {
            return None;
        }
        let y = page_y(frame.vertical, 0.0, &self.page)? - self.body_top;
        (y < line.max(f64::EPSILON)).then_some(y)
    }

    /// Whether a frame a header or footer places on the page stays out of
    /// the page's body, which Word would wrap around it.
    fn clears_body(&self, frame: &TextFrame) -> bool {
        let height = frame
            .height
            .map(|(height, _)| height)
            .or_else(|| self.least_height(&frame.blocks));
        let Some(height) = height else {
            return false;
        };
        page_y(frame.vertical, height, &self.page)
            .is_some_and(|top| top + height <= self.body_top || top >= self.body_bottom)
    }

    /// The frame's blocks in a block of its width and height.
    fn frame_body(&mut self, frame: &TextFrame) -> String {
        let saved = self.cell_width;
        self.cell_width = frame.width;
        let content = self.capture(|g| g.blocks(&frame.blocks, false));
        self.cell_width = saved;
        let width = frame.width.map_or("100%".to_string(), pt);
        match frame.height {
            Some((height, true)) => {
                format!("block(width: {width}, height: {})[{content}]", pt(height))
            }
            // A minimum height: as tall as the text when that is taller.
            Some((height, false)) => format!(
                "layout(size => {{ let c = block(width: {width})[{content}]; block(width: {width}, height: calc.max(measure(c).height, {}), c) }})",
                pt(height)
            ),
            None => format!("block(width: {width})[{content}]"),
        }
    }

    /// The frame's left edge in the column, when its width is known.
    fn frame_x(&self, frame: &TextFrame) -> Option<f64> {
        let width = frame.width?;
        let (start, span) = match frame.horizontal.from {
            PositionFrom::Page => (-self.page.margin_left, self.page.width),
            PositionFrom::Margin | PositionFrom::Text => (0.0, self.text_width()),
        };
        Some(frame.horizontal.place.along(start, span, width))
    }

    /// A frame text runs beside, laid out like a wrapped picture; its top
    /// is `y` from the text's.
    fn beside_frame(&mut self, frame: &TextFrame, y: f64) -> Beside {
        let width = frame.width.unwrap_or_default();
        let x = self.frame_x(frame).unwrap_or_default();
        let column = self.text_width();
        let gaps = frame.gaps;
        let (side, left, reserve) = if x + width / 2.0 < column / 2.0 {
            ("left", x, x + width + gaps.right)
        } else {
            ("right", gaps.left, column - x + gaps.left)
        };
        Beside {
            side,
            reserve: Some(reserve),
            picture: self.padded_frame(frame, left, y),
            bottom: None,
        }
    }

    /// A frame text goes on below: in the flow at its left edge, `y` below
    /// the text's top.
    fn block_frame(&mut self, frame: &TextFrame, y: f64) {
        let x = self.frame_x(frame).unwrap_or(0.0);
        let body = self.padded_frame(frame, x, y);
        let _ = writeln!(self.out, "#block(width: 100%)[#{body}]");
    }

    /// A frame at the foot of the page's text, which ends above it.
    fn foot_frame(&mut self, frame: &TextFrame) {
        let x = self.frame_x(frame).unwrap_or(0.0);
        let body = self.frame_body(frame);
        let _ = writeln!(
            self.out,
            "#place(bottom + left, float: true, clearance: {}, dx: {}, {body})",
            pt(frame.gaps.top),
            pt(x)
        );
    }

    /// The frame `left` and `y` into the space it takes, its gap below. One
    /// that starts above the text (a letterhead in the top margin) takes
    /// only what reaches into it.
    fn padded_frame(&mut self, frame: &TextFrame, left: f64, y: f64) -> String {
        let body = self.frame_body(frame);
        let gap = frame.gaps.bottom;
        if y >= 0.0 {
            return format!(
                "pad(left: {}, top: {}, bottom: {})[#{body}]",
                pt(left),
                pt(y),
                pt(gap)
            );
        }
        let body = full_height(&body);
        format!(
            "pad(left: {})[#context {{ let c = {body}; block(width: 100%, height: calc.max(0pt, measure(c).height + {}), place(top + left, dy: {}, c)) }}]",
            pt(left),
            pt(y + gap),
            pt(y)
        )
    }

    /// A frame text runs under: placed over it, from a zero-height block
    /// where the frame stands in the flow.
    fn overlay_frame(&mut self, frame: &TextFrame) {
        let mut body = self.frame_body(frame);
        let width = frame.width.unwrap_or(self.column_width);
        let height = frame.height.map_or(0.0, |(h, _)| h);
        if frame.width.is_some() && frame.height.is_none() {
            body = full_height(&body);
        }
        // Of a height only Typst knows: hung on the line it is placed by.
        if frame.height.is_none() && frame.vertical.from != PositionFrom::Text {
            let align = match frame.vertical.place {
                Placement::Center => Some("horizon"),
                Placement::End => Some("bottom"),
                Placement::Start | Placement::Offset(_) => None,
            };
            if let Some(align) = align {
                body = format!(
                    "block(width: {}, height: 0pt, place({align} + left, {body}))",
                    pt(width)
                );
            }
        }
        let place = place_code(
            frame.horizontal,
            frame.vertical,
            (width, height),
            &body,
            &self.page,
        );
        let _ = writeln!(
            self.out,
            "#block(width: 100%, height: 0pt, sticky: true)[{place}]"
        );
    }

    /// A drop cap: the capital from the first line's cap height down to
    /// the baseline of line `lines` of `next`, which runs beside it.
    fn drop_cap(
        &mut self,
        frame: &TextFrame,
        next: &Paragraph,
        lines: u32,
        rest: &[Block],
    ) -> (usize, f64) {
        let capital = self.capital(frame);
        let (above, below) = self.line_box(next);
        let pitch = above + below;
        let lines = f64::from(lines);
        // The capital's foot on line `lines`'s baseline.
        let baseline = (lines - 1.0) * pitch + above;
        let beside = Beside {
            side: "left",
            reserve: None,
            picture: format!(
                "context {{ let c = box(text(top-edge: \"cap-height\", bottom-edge: \"baseline\")[{capital}]); let m = measure(c); block(width: m.width + {}, height: {}, place(top + left, dy: {} - m.height, c)) }}",
                pt(frame.gaps.right),
                pt(baseline),
                pt(baseline)
            ),
            // Exactly `lines` lines start above it.
            bottom: Some((lines - 0.5) * pitch),
        };
        self.wrap_region(&beside, rest, 0, None)
    }

    /// A drop cap in the left margin, beside the next paragraph's top.
    fn margin_cap(&mut self, frame: &TextFrame) {
        let capital = self.capital(frame);
        let _ = writeln!(
            self.out,
            "#block(width: 100%, height: 0pt, sticky: true)[#context {{ let c = box(text(top-edge: \"cap-height\", bottom-edge: \"baseline\")[{capital}]); place(top + left, dx: -measure(c).width - {}, c) }}]",
            pt(frame.gaps.right)
        );
    }

    /// The text of a drop cap frame's paragraphs, as runs.
    fn capital(&mut self, frame: &TextFrame) -> String {
        self.capture(|g| {
            for block in &frame.blocks {
                if let Block::Paragraph(paragraph) = block {
                    g.inlines(paragraph);
                }
            }
        })
    }
}

/// `body` as tall as it is: Typst squeezes a table's rows into the block
/// it is placed in, however short.
fn full_height(body: &str) -> String {
    format!("context {{ let c = {body}; block(height: measure(c).height, c) }}")
}

/// The feature a frame this layout cannot place is reported as.
fn feature(frame: &TextFrame) -> &'static str {
    match frame.blocks.first() {
        Some(Block::Table(_)) => "floating-tables",
        _ => "frames",
    }
}

/// Another frame or a table follows, not text that could run beside.
fn starts_with_float(rest: &[Block]) -> bool {
    matches!(rest.first(), Some(Block::Frame(_) | Block::Table(_)))
}
