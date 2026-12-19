//! Frames (`w:framePr`). A frame text runs beside goes through the same
//! layout as a wrapped picture (`wrap.rs`): its paragraphs are the
//! "picture", the paragraphs after it run beside. A drop cap is such a
//! frame holding a capital that spans the next paragraph's first lines.
//! A frame text goes on below sits in the flow; one text runs under is
//! placed over it.

use std::fmt::Write;

use super::Generator;
use super::page::place_code;
use super::wrap::Beside;
use crate::markup::pt;
use crate::model::{Block, DropCap, FrameWrap, Paragraph, Placement, PositionFrom, TextFrame};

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
    /// Writes a frame found among `blocks` before `rest`.
    pub(super) fn frame(&mut self, frame: &TextFrame, rest: &[Block], top_level: bool) -> Taken {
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
            FrameWrap::Around => {
                if top_level && let Some(beside) = self.beside_frame(frame) {
                    return Taken::beside(self.wrap_region(&beside, rest, 0, None));
                }
                // Drawn with the text below it.
                self.unsupported.insert("frames");
                self.block_frame(frame);
            }
            FrameWrap::NotBeside => {
                if frame.vertical.from != PositionFrom::Text {
                    self.approximations.insert("frame-position");
                }
                self.block_frame(frame);
            }
        }
        Taken {
            in_flow: true,
            ..Taken::default()
        }
    }

    /// The frame's paragraphs in a block of its width and height.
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
        let column = self.column_width;
        Some(match (frame.horizontal.from, frame.horizontal.place) {
            (PositionFrom::Page, Placement::Offset(x)) => x - self.page.margin_left,
            (_, Placement::Offset(x)) => x,
            (_, Placement::Start) => 0.0,
            (_, Placement::Center) => (column - width) / 2.0,
            (_, Placement::End) => column - width,
        })
    }

    /// A frame text runs beside, laid out like a wrapped picture: it needs
    /// a width, a place at the left or right, and a position from the text.
    fn beside_frame(&mut self, frame: &TextFrame) -> Option<Beside> {
        let width = frame.width?;
        let x = self.frame_x(frame)?;
        if frame.vertical.from != PositionFrom::Text || frame.horizontal.place == Placement::Center
        {
            return None;
        }
        let y = match frame.vertical.place {
            Placement::Offset(y) => y.max(0.0),
            _ => 0.0,
        };
        if y > 0.0 {
            self.approximations.insert("text-wrap-offset");
        }
        let column = self.column_width;
        let body = self.frame_body(frame);
        let (gap, space_y) = (frame.space_x, frame.space_y);
        Some(if x + width / 2.0 < column / 2.0 {
            Beside {
                side: "left",
                reserve: Some(x + width + gap),
                picture: format!(
                    "pad(left: {}, top: {}, bottom: {})[#{body}]",
                    pt(x.max(0.0)),
                    pt(y),
                    pt(space_y)
                ),
                bottom: None,
            }
        } else {
            Beside {
                side: "right",
                reserve: Some(column - x + gap),
                picture: format!(
                    "pad(left: {}, top: {}, bottom: {})[#{body}]",
                    pt(gap),
                    pt(y),
                    pt(space_y)
                ),
                bottom: None,
            }
        })
    }

    /// A frame text goes on below: in the flow at its left edge.
    fn block_frame(&mut self, frame: &TextFrame) {
        let x = self.frame_x(frame).unwrap_or(0.0);
        let y = match (frame.vertical.from, frame.vertical.place) {
            (PositionFrom::Text, Placement::Offset(y)) => y.max(0.0),
            _ => 0.0,
        };
        let body = self.frame_body(frame);
        let _ = writeln!(
            self.out,
            "#block(width: 100%)[#pad(left: {}, top: {}, bottom: {})[#{body}]]",
            pt(x),
            pt(y),
            pt(frame.space_y)
        );
    }

    /// A frame text runs under: placed over it, from a zero-height block
    /// where the frame stands in the flow.
    fn overlay_frame(&mut self, frame: &TextFrame) {
        let body = self.frame_body(frame);
        let width = frame.width.unwrap_or(self.column_width);
        let height = frame.height.map_or(0.0, |(h, _)| h);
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
                pt(frame.space_x),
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
            pt(frame.space_x)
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
