//! Text wrapped around a floating picture, shape, frame or table (`frames.rs`
//! places the last two). Typst has no such wrapping, so a picture at the left or right of the column that text runs beside is laid
//! out in a two-column grid: the picture on its side, and in the narrower
//! column the anchor paragraph and the plain paragraphs after it, as long as
//! their lines start above the picture's bottom. The paragraph that crosses
//! it is split between two words, found by measuring, and goes on at full
//! width below. Top-and-bottom wrapping puts the picture in a block of its
//! own above the paragraph.

use std::fmt::Write;

use super::Generator;
use super::decoration::Frame;
use crate::markup::pt;
use crate::model::{
    Align, Anchor, Block, Floating, Inline, Paragraph, Placement, Position, PositionFrom, Wrap,
    WrapKind, WrapSides,
};

/// Typst function laying out a wrapped picture and its paragraphs, written
/// once in the preamble. `side` is the picture's side, `reserve` the width
/// it keeps (picture and gap), `bottom` the picture's bottom below the
/// anchor paragraph's top; `auto` for either measures the picture. Each paragraph is a dictionary with its whole
/// markup (`full`), its words, `head`/`tail` builders for a split, its line
/// height (`lh`) and the gap above it (`gap`).
pub(super) const HELPERS: &str = "\
#let bloomcast-wrap(side, reserve, picture, bottom, paras) = layout(size => {
  let reserve = if reserve == auto { measure(picture).width } else { reserve }
  let bottom = if bottom == auto { measure(picture).height } else { bottom }
  let narrow = size.width - reserve
  let fits(items, lh) = measure(block(width: narrow, items.join())).height - lh < bottom
  let beside = ()
  let below = ()
  let i = 0
  while i < paras.len() {
    let p = paras.at(i)
    let lead = if i == 0 { [] } else { v(p.gap) }
    i += 1
    if fits(beside + (lead + p.full,), p.lh) {
      beside.push(lead + p.full)
      continue
    }
    let head = p.head
    let tail = p.tail
    let (lo, hi) = (0, p.words.len() - 1)
    while lo < hi {
      let mid = calc.quo(lo + hi + 1, 2)
      if fits(beside + (lead + head(p.words.slice(0, mid)),), p.lh) { lo = mid } else { hi = mid - 1 }
    }
    if lo > 0 {
      beside.push(lead + head(p.words.slice(0, lo)))
      below.push(tail(p.words.slice(lo)))
    } else {
      below.push(lead + p.full)
    }
    break
  }
  for p in paras.slice(i) { below.push(v(p.gap) + p.full) }
  let text = block(width: narrow, beside.join())
  let cells = if side == \"left\" { (picture, text) } else { (text, picture) }
  let widths = if side == \"left\" { (reserve, narrow) } else { (narrow, reserve) }
  block(breakable: false, grid(columns: widths, ..cells))
  below.join()
})
";

/// Something text runs beside: its side, the width it keeps and its
/// bottom (`None`: measured), and its markup.
pub(super) struct Beside {
    pub side: Side,
    pub reserve: Option<f64>,
    pub picture: String,
    pub bottom: Option<f64>,
}

/// Word runs text beside a float only where an inch is left for it.
const MIN_BESIDE: f64 = 72.0;

/// The side of the column a float stands at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
}

/// Where text finds room around a float.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Room {
    /// Beside it, the float standing at this side.
    Beside(Side),
    /// Only above and below it.
    Below,
}

/// Where text goes around a float with `left` and `right` points free
/// beside it; `None` when on both sides, which this layout cannot fill.
pub(super) fn room(left: f64, right: f64, sides: WrapSides) -> Option<Room> {
    let (may_left, may_right) = match sides {
        WrapSides::Both => (true, true),
        WrapSides::Left => (true, false),
        WrapSides::Right => (false, true),
        WrapSides::Largest => (left > right, left <= right),
    };
    match (
        may_left && left >= MIN_BESIDE,
        may_right && right >= MIN_BESIDE,
    ) {
        (true, true) => None,
        (true, false) => Some(Room::Beside(Side::Right)),
        (false, true) => Some(Room::Beside(Side::Left)),
        (false, false) => Some(Room::Below),
    }
}

/// Most paragraphs that may run beside one picture.
const MAX_BESIDE: usize = 40;

/// Where a wrapped picture goes in its column.
struct Placed<'a> {
    content: &'a Floating,
    /// Left edge from the column's left edge, in points.
    x: f64,
    /// Top from the anchor paragraph's top, in points.
    y: f64,
    wrap: Wrap,
    room: Room,
}

impl Generator<'_> {
    /// The index of the paragraph's anchor that text wraps around, when
    /// this backend can lay the wrapping out.
    pub(super) fn wrap_anchor(&self, paragraph: &Paragraph) -> Option<usize> {
        paragraph.anchors.iter().position(|anchor| {
            anchor.vertical.from == PositionFrom::Text && self.placed(anchor).is_some()
        })
    }

    /// Lays out `blocks[index]`, whose anchor `which` text wraps around, and
    /// the paragraphs after it that may run beside the picture. Returns how
    /// many blocks were written and the space after the last one.
    pub(super) fn wrapped(&mut self, blocks: &[Block], index: usize, which: usize) -> (usize, f64) {
        let Block::Paragraph(first) = &blocks[index] else {
            return (0, 0.0);
        };
        let anchor = &first.anchors[which];
        let placed = self.placed(anchor).expect("wrap_anchor checked it");
        let wrap = placed.wrap;
        let mut first = first.clone();
        first.anchors.remove(which);
        let (width, height) = placed.content.size();
        let body = self.floating(placed.content);
        let bottom = (placed.y + height + wrap.bottom).max(0.0);
        // At the right, the cell starts where the reserved width does.
        let x = match placed.room {
            Room::Beside(Side::Right) => wrap.left,
            Room::Beside(Side::Left) | Room::Below => placed.x,
        };
        let picture = format!(
            "block(width: 100%, height: {})[#place(top + left, dx: {}, dy: {}, {})]",
            pt(bottom),
            pt(x),
            pt(placed.y),
            body
        );
        let line = self.line_pitch(&first);
        self.note_lines_above(placed.y, line);
        let Room::Beside(side) = placed.room else {
            let _ = writeln!(self.out, "#{picture}");
            self.paragraph(&first, Frame::default());
            return (1, first.props.space_after.unwrap_or(0.0));
        };
        let reserve = match side {
            Side::Left => placed.x + width + wrap.right,
            Side::Right => self.text_width() - placed.x + wrap.left,
        };
        let beside = Beside {
            side,
            reserve: Some(reserve),
            picture,
            bottom: Some(bottom),
        };
        self.wrap_region(&beside, blocks, index, Some(&first))
    }

    /// Writes `bloomcast-wrap` for `beside` and the paragraphs from
    /// `blocks[start]` on that may run beside it (`first` in place of the
    /// first one). Returns how many blocks it took and the space after the
    /// last.
    pub(super) fn wrap_region(
        &mut self,
        beside: &Beside,
        blocks: &[Block],
        start: usize,
        first: Option<&Paragraph>,
    ) -> (usize, f64) {
        let length = |value: Option<f64>| value.map_or("auto".to_string(), |v| pt(v.max(0.0)));
        let _ = writeln!(
            self.out,
            "#bloomcast-wrap(\"{}\", {}, {}, {}, (",
            match beside.side {
                Side::Left => "left",
                Side::Right => "right",
            },
            length(beside.reserve),
            beside.picture,
            length(beside.bottom)
        );
        let mut count = 0;
        let mut after: f64 = 0.0;
        while count < MAX_BESIDE {
            let paragraph = match (blocks.get(start + count), first) {
                (Some(Block::Paragraph(_)), Some(first)) if count == 0 => first,
                (Some(Block::Paragraph(p)), _) if beside_candidate(p) => p,
                _ => break,
            };
            let gap = after.max(paragraph.props.space_before.unwrap_or(0.0));
            self.wrap_item(paragraph, gap);
            after = paragraph.props.space_after.unwrap_or(0.0);
            count += 1;
        }
        self.out.push_str("))\n");
        (count, after)
    }

    /// One paragraph of a wrap: its markup whole, and split.
    fn wrap_item(&mut self, paragraph: &Paragraph, gap: f64) {
        let full = self.capture(|g| g.paragraph(paragraph, Frame::default()));
        let words = self.words(paragraph);
        let justify = paragraph.props.align == Some(Align::Justify);
        let head = self.capture(|g| {
            g.body = Some(if justify {
                "#ws.join()#linebreak(justify: true)".to_string()
            } else {
                "#ws.join()".to_string()
            });
            g.paragraph(paragraph, Frame::default());
        });
        let mut rest = paragraph.clone();
        rest.label = None;
        rest.anchors.clear();
        rest.props.first_line = None;
        let tail = self.capture(|g| {
            g.body = Some("#ws.join()".to_string());
            g.paragraph(&rest, Frame::default());
        });
        let (above, below) = self.line_box(paragraph);
        let _ = writeln!(
            self.out,
            "(full: [{full}], words: ({}), head: ws => [{head}], tail: ws => [{tail}], lh: {}, gap: {}),",
            words.iter().map(|w| format!("[{w}],")).collect::<String>(),
            pt(above + below),
            pt(gap)
        );
    }

    /// A paragraph's text as pieces it may be split between: each word
    /// with the space after it, and every other inline on its own. A
    /// paragraph with tabs is one piece.
    fn words(&mut self, paragraph: &Paragraph) -> Vec<String> {
        let has_text = paragraph
            .inlines
            .iter()
            .any(|i| matches!(i, Inline::Text { .. }));
        if !has_text
            || paragraph
                .inlines
                .iter()
                .any(|i| matches!(i, Inline::Tab(_)))
        {
            let mark = paragraph.mark.clone();
            return vec![self.capture(|g| {
                if !has_text {
                    g.text_run("\u{200B}", &mark);
                }
                g.inlines(paragraph);
            })];
        }
        let mut words = Vec::new();
        for inline in &paragraph.inlines {
            match inline {
                Inline::Text { text, props } => {
                    for piece in text.split_inclusive(' ') {
                        words.push(self.capture(|g| g.text_run(piece, props)));
                    }
                }
                other => words.push(self.capture(|g| g.inline(other))),
            }
        }
        words
    }

    /// What `f` writes, kept apart from the output.
    pub(super) fn capture(&mut self, f: impl FnOnce(&mut Self)) -> String {
        let saved = std::mem::take(&mut self.out);
        f(self);
        std::mem::replace(&mut self.out, saved)
    }

    /// Where a float text makes way for goes in its column, or `None` when
    /// this layout cannot put the text around it.
    fn placed<'a>(&self, anchor: &'a Anchor) -> Option<Placed<'a>> {
        let wrap = anchor.wrap?;
        let content = &anchor.content;
        let (width, _) = content.size();
        let x = self.column_x(anchor.horizontal, width);
        let room = match wrap.kind {
            WrapKind::TopAndBottom => Room::Below,
            WrapKind::Square => room(
                x - wrap.left,
                self.text_width() - x - width - wrap.right,
                wrap.sides,
            )?,
        };
        let y = match anchor.vertical.place {
            Placement::Offset(y) => y,
            _ => 0.0,
        };
        Some(Placed {
            content,
            x,
            y,
            wrap,
            room,
        })
    }

    /// The left edge in the column of a float `width` points wide.
    pub(super) fn column_x(&self, horizontal: Position, width: f64) -> f64 {
        let (start, span) = match horizontal.from {
            PositionFrom::Page => (-self.page.margin_left, self.page.width),
            PositionFrom::Margin | PositionFrom::Text => (0.0, self.text_width()),
        };
        horizontal.place.along(start, span, width)
    }

    /// Notes a float whose top is `y` below its text's when a `line` fits
    /// above it: Word keeps the lines there at full width.
    pub(super) fn note_lines_above(&mut self, y: f64, line: f64) {
        if y > 0.0 && y >= line {
            self.approximations.insert("text-wrap-offset");
        }
    }
}

/// A paragraph that may run beside a picture: no borders or shading, no
/// picture of its own that text wraps around, no page break before it.
fn beside_candidate(paragraph: &Paragraph) -> bool {
    let props = &paragraph.props;
    props.borders.as_ref().is_none_or(|b| b.is_empty())
        && props.shading.is_none()
        && props.page_break_before != Some(true)
        && paragraph.anchors.iter().all(|a| a.wrap.is_none())
}
