//! Text wrapped around a floating picture. Typst has no such wrapping, so a
//! picture at the left or right of the column that text runs beside is laid
//! out in a two-column grid: the picture on its side, and in the narrower
//! column the anchor paragraph and the plain paragraphs after it, as long as
//! their lines start above the picture's bottom. The paragraph that crosses
//! it is split between two words, found by measuring, and goes on at full
//! width below. Top-and-bottom wrapping puts the picture in a block of its
//! own above the paragraph.

use std::fmt::Write;

use super::Generator;
use super::decoration::Frame;
use super::page::image_call;
use crate::markup::pt;
use crate::model::{
    Align, Anchor, Block, Floating, Image, Inline, Paragraph, Placement, PositionFrom, WrapKind,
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
    pub side: &'static str,
    pub reserve: Option<f64>,
    pub picture: String,
    pub bottom: Option<f64>,
}

/// Most paragraphs that may run beside one picture.
const MAX_BESIDE: usize = 40;

/// Where a wrapped picture goes in its column.
struct Placed<'a> {
    image: &'a Image,
    /// Left edge from the column's left edge, in points.
    x: f64,
    /// Top from the anchor paragraph's top, in points.
    y: f64,
}

impl Generator<'_> {
    /// The index of the paragraph's anchor that text wraps around, when
    /// this backend can lay the wrapping out.
    pub(super) fn wrap_anchor(&self, paragraph: &Paragraph) -> Option<usize> {
        paragraph.anchors.iter().position(|anchor| {
            anchor.wrap.is_some()
                && matches!(anchor.content, Floating::Image(_))
                && anchor.vertical.from == PositionFrom::Text
                && self.placed(anchor).is_some()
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
        let wrap = anchor.wrap.expect("wrap_anchor checked it");
        let placed = self.placed(anchor).expect("wrap_anchor checked it");
        let mut first = first.clone();
        first.anchors.remove(which);
        let (width, height) = (placed.image.width, placed.image.height);
        let bottom = (placed.y + height + wrap.bottom).max(0.0);
        let picture = format!(
            "block(width: 100%, height: {})[#place(top + left, dx: {}, dy: {}, {})]",
            pt(bottom),
            pt(placed.x),
            pt(placed.y),
            image_call(placed.image, self.fonts)
        );
        if wrap.kind == WrapKind::TopAndBottom {
            let _ = writeln!(self.out, "#{picture}");
            self.paragraph(&first, Frame::default());
            return (1, first.props.space_after.unwrap_or(0.0));
        }
        if placed.y > 0.0 {
            // Word keeps the lines above the picture at full width.
            self.approximations.insert("text-wrap-offset");
        }
        let column = self.column_width;
        let left = placed.x + width / 2.0 < column / 2.0;
        let (side, reserve, picture) = if left {
            ("left", placed.x + width + wrap.right, picture)
        } else {
            // The cell starts where the reserved width does.
            let start = placed.x - wrap.left;
            let picture = picture.replacen(
                &format!("dx: {}", pt(placed.x)),
                &format!("dx: {}", pt(placed.x - start)),
                1,
            );
            ("right", column - start, picture)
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
            beside.side,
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

    /// A picture's place in the column, or `None` for one centred (text
    /// on both sides) or of a position this layout cannot follow.
    fn placed<'a>(&self, anchor: &'a Anchor) -> Option<Placed<'a>> {
        let Floating::Image(image) = &anchor.content else {
            return None;
        };
        let column = self.column_width;
        let x = match (anchor.horizontal.from, anchor.horizontal.place) {
            (PositionFrom::Page, Placement::Offset(x)) => x - self.page.margin_left,
            (_, Placement::Offset(x)) => x,
            (_, Placement::Start) => 0.0,
            (_, Placement::End) => column - image.width,
            (_, Placement::Center) if anchor.wrap?.kind == WrapKind::TopAndBottom => {
                (column - image.width) / 2.0
            }
            (_, Placement::Center) => return None,
        };
        let y = match anchor.vertical.place {
            Placement::Offset(y) => y,
            _ => 0.0,
        };
        Some(Placed { image, x, y })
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
