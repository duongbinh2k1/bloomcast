//! Paragraph borders (`w:pBdr`) and shading (`w:shd`).
//!
//! Word paints both across the paragraph's column, from its left to its
//! right indent, overhanging each side a little; left and right lines stand
//! their `w:space` outside the text without moving it, top and bottom lines
//! take their space and width out of the paragraph's height. Consecutive
//! paragraphs with the same borders and indents share one frame: the top
//! line only above the first, the bottom line only below the last, the
//! `between` line above each of the others, and shading runs through the gaps.

use std::fmt::Write;

use crate::markup::{pt, string_on_one_line};
use crate::model::{BorderLine, LineStyle, Paragraph, ParagraphProps};

/// How far Word's paragraph shading and borders reach past the text column
/// on each side, measured on Word exports (office2pdf's notes, issue #644).
const OVERHANG: f64 = 1.44;

/// Where a paragraph sits in a group sharing one border frame.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Frame {
    pub joins_previous: bool,
    pub joins_next: bool,
    /// The gap to the next paragraph, painted inside this one.
    pub gap_below: f64,
}

/// Whether two paragraphs share one border frame.
pub(super) fn joined(first: &Paragraph, second: &Paragraph) -> bool {
    let (a, b) = (&first.props, &second.props);
    match (&a.borders, &b.borders) {
        (Some(x), Some(y)) => {
            !x.is_empty()
                && x == y
                && a.indent_left == b.indent_left
                && a.indent_right == b.indent_right
        }
        _ => false,
    }
}

/// Whether the gap below a joined paragraph is painted (shading or side
/// lines run through it) rather than left as plain spacing.
pub(super) fn paints_gap(props: &ParagraphProps) -> bool {
    fill(props).is_some()
        || props
            .borders
            .as_ref()
            .is_some_and(|b| b.left.is_some() || b.right.is_some())
}

fn fill(props: &ParagraphProps) -> Option<&str> {
    props.shading.as_deref().filter(|f| !f.is_empty())
}

/// Arguments for the paragraph's inner `block` (", fill: …, stroke: …"),
/// empty when it has neither borders nor shading. Sets `double` when a
/// double line was drawn as a single one.
pub(super) fn block_args(props: &ParagraphProps, frame: Frame, double: &mut bool) -> String {
    let borders = props.borders.as_deref().cloned().unwrap_or_default();
    let top = if frame.joins_previous {
        borders.between.as_ref()
    } else {
        borders.top.as_ref()
    };
    let bottom = (!frame.joins_next)
        .then_some(borders.bottom.as_ref())
        .flatten();
    let fill = fill(props);
    if fill.is_none()
        && [top, bottom, borders.left.as_ref(), borders.right.as_ref()]
            .iter()
            .all(Option::is_none)
    {
        return String::new();
    }
    let mut args = String::new();
    if let Some(color) = fill {
        let _ = write!(
            args,
            ", fill: rgb({})",
            string_on_one_line(&format!("#{color}"))
        );
    }
    let sides = [
        ("top", top),
        ("left", borders.left.as_ref()),
        ("bottom", bottom),
        ("right", borders.right.as_ref()),
    ];
    let strokes: Vec<String> = sides
        .iter()
        .filter_map(|(name, line)| line.map(|l| format!("{name}: {}", stroke(l, double))))
        .collect();
    if !strokes.is_empty() {
        let _ = write!(args, ", stroke: ({})", strokes.join(", "));
    }
    // Typst centres a stroke on the block's edge: half of it falls inside.
    let reserve = |line: Option<&BorderLine>| line.map_or(0.0, |l| l.space + l.thickness() / 2.0);
    let _ = write!(
        args,
        ", inset: (top: {}, bottom: {}), outset: (left: {}, right: {})",
        pt(reserve(top)),
        pt(reserve(bottom) + frame.gap_below),
        pt(OVERHANG + borders.left.as_ref().map_or(0.0, |l| l.space)),
        pt(OVERHANG + borders.right.as_ref().map_or(0.0, |l| l.space)),
    );
    args
}

/// A Typst stroke for one line; a double line is drawn as one line in the
/// middle of its band (it still takes the double line's room).
fn stroke(line: &BorderLine, double: &mut bool) -> String {
    let color = line.color.as_deref().unwrap_or("000000");
    let dash = match line.style {
        LineStyle::Dotted => ", dash: \"dotted\"",
        LineStyle::Dashed => ", dash: \"dashed\"",
        LineStyle::Solid => "",
        LineStyle::Double => {
            *double = true;
            ""
        }
    };
    format!(
        "(paint: rgb({}), thickness: {}{dash})",
        string_on_one_line(&format!("#{color}")),
        pt(line.width)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ParagraphBorders;

    fn line(space: f64) -> BorderLine {
        BorderLine {
            width: 1.0,
            color: None,
            space,
            style: LineStyle::Solid,
        }
    }

    fn bordered() -> ParagraphProps {
        ParagraphProps {
            borders: Some(Box::new(ParagraphBorders {
                top: Some(line(1.0)),
                bottom: Some(line(2.0)),
                between: Some(BorderLine {
                    color: Some("FF0000".into()),
                    ..line(3.0)
                }),
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn undecorated_paragraphs_get_no_block_arguments() {
        let mut double = false;
        assert_eq!(
            block_args(&ParagraphProps::default(), Frame::default(), &mut double),
            ""
        );
        let cleared = ParagraphProps {
            borders: Some(Box::default()),
            shading: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(block_args(&cleared, Frame::default(), &mut double), "");
    }

    #[test]
    fn a_lone_paragraph_takes_top_and_bottom_room() {
        let mut double = false;
        let args = block_args(&bordered(), Frame::default(), &mut double);
        assert!(
            args.contains("inset: (top: 1.5pt, bottom: 2.5pt)"),
            "{args}"
        );
        assert!(
            args.contains("outset: (left: 1.44pt, right: 1.44pt)"),
            "{args}"
        );
        assert!(!args.contains("fill"), "{args}");
    }

    #[test]
    fn joined_paragraphs_draw_the_between_line_and_drop_inner_edges() {
        let mut double = false;
        let middle = Frame {
            joins_previous: true,
            joins_next: true,
            gap_below: 4.0,
        };
        let args = block_args(&bordered(), middle, &mut double);
        assert!(args.contains("top: (paint: rgb(\"#FF0000\")"), "{args}");
        assert!(!args.contains("bottom: (paint"), "{args}");
        assert!(args.contains("inset: (top: 3.5pt, bottom: 4pt)"), "{args}");
        assert!(!double);
    }
}
