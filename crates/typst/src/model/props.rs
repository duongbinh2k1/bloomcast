//! Resolved paragraph and run properties: alignment, spacing, borders, tabs.

use super::drawing::FrameProps;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineSpacing {
    /// Multiple of the font's natural line (240ths in Word: 1.0 = single).
    Auto(f64),
    /// At least this many points.
    AtLeast(f64),
    /// Exactly this many points.
    Exact(f64),
}

/// Paragraph properties after resolution (missing values take Word's defaults).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParagraphProps {
    pub align: Option<Align>,
    pub indent_left: Option<f64>,
    pub indent_right: Option<f64>,
    /// Positive: first-line indent; negative: hanging indent.
    pub first_line: Option<f64>,
    pub space_before: Option<f64>,
    pub space_after: Option<f64>,
    pub line: Option<LineSpacing>,
    pub page_break_before: Option<bool>,
    pub keep_next: Option<bool>,
    /// `w:keepLines`: the paragraph is not split across pages.
    pub keep_lines: Option<bool>,
    /// `w:widowControl`: no lone first or last line at a page edge. On
    /// unless a style or the paragraph turns it off: Word 2016 and
    /// LibreOffice both keep a paragraph's first line off the page bottom
    /// when no style says anything (measured against Word PDFs).
    pub widow_control: Option<bool>,
    /// Tab stop positions from the left indent, in points (clear stops removed).
    pub tabs: Option<Vec<TabStop>>,
    /// `w:pBdr` (all sides `None` when it clears a style's borders).
    pub borders: Option<Box<ParagraphBorders>>,
    /// `RRGGBB` paragraph shading (`w:shd`).
    pub shading: Option<String>,
    /// `w:framePr`.
    pub frame: Option<Box<FrameProps>>,
}

/// A paragraph's `w:pBdr`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParagraphBorders {
    pub top: Option<BorderLine>,
    pub left: Option<BorderLine>,
    pub bottom: Option<BorderLine>,
    pub right: Option<BorderLine>,
    /// Drawn between paragraphs that share these borders.
    pub between: Option<BorderLine>,
}

impl ParagraphBorders {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// One border line.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderLine {
    /// Line width in points (`w:sz` is in eighths).
    pub width: f64,
    /// `RRGGBB`; `None` = automatic (black).
    pub color: Option<String>,
    /// Gap between the line and the text, in points.
    pub space: f64,
    pub style: LineStyle,
}

impl BorderLine {
    /// Room the line takes across its own direction: a double rule is two
    /// lines of the width with a gap of the width between them.
    pub fn thickness(&self) -> f64 {
        if self.style == LineStyle::Double {
            self.width * 3.0
        } else {
            self.width
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    Solid,
    Dotted,
    Dashed,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabStop {
    /// From the left margin (the text column's left edge), in points.
    pub position: f64,
    pub kind: TabKind,
    pub leader: TabLeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Center,
    Right,
    /// Aligns the number's decimal point; drawn as a right stop.
    Decimal,
    /// Removes an inherited stop at this position.
    Clear,
}

/// What fills the space a tab leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabLeader {
    #[default]
    None,
    Dot,
    Hyphen,
    Underscore,
    MiddleDot,
}

/// Inherited stops with `over`'s merged in: a stop of `over` replaces the
/// one at its position, a clear stop removes it.
pub fn merge_tabs(base: Option<&[TabStop]>, over: Option<&[TabStop]>) -> Option<Vec<TabStop>> {
    let Some(over) = over else {
        return base.map(<[TabStop]>::to_vec);
    };
    let same = |a: &TabStop, b: &TabStop| (a.position - b.position).abs() < 0.01;
    let mut merged: Vec<TabStop> = base
        .unwrap_or_default()
        .iter()
        .filter(|b| !over.iter().any(|o| same(o, b)))
        .copied()
        .collect();
    merged.extend(over.iter().copied());
    merged.sort_by(|a, b| a.position.total_cmp(&b.position));
    Some(merged)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunProps {
    /// Word font name as written in the document (substituted later).
    pub font: Option<String>,
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub caps: Option<bool>,
    /// `RRGGBB`.
    pub color: Option<String>,
    /// `RRGGBB` background (highlight or run shading).
    pub highlight: Option<String>,
    pub vertical: Option<VerticalAlign>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlign {
    Superscript,
    Subscript,
}

impl ParagraphProps {
    /// `over` wins where it says something.
    pub fn overlay(&self, over: &Self) -> Self {
        let merged = overlay!(
            self,
            over,
            [
                align,
                indent_left,
                indent_right,
                first_line,
                space_before,
                space_after,
                line,
                page_break_before,
                keep_next,
                keep_lines,
                widow_control,
                borders,
                shading
            ]
        );
        let frame = match (&self.frame, &over.frame) {
            (Some(base), Some(over)) => Some(Box::new(base.overlay(over))),
            (base, over) => over.clone().or_else(|| base.clone()),
        };
        Self {
            tabs: merge_tabs(self.tabs.as_deref(), over.tabs.as_deref()),
            frame,
            ..merged
        }
    }
}

impl RunProps {
    /// `over` wins where it says something.
    pub fn overlay(&self, over: &Self) -> Self {
        overlay!(
            self,
            over,
            [
                font, size, bold, italic, underline, strike, caps, color, highlight, vertical
            ]
        )
    }

    pub fn size_or_default(&self) -> f64 {
        self.size.unwrap_or(DEFAULT_FONT_SIZE)
    }
}

/// Word's built-in default when neither styles nor docDefaults give a size.
pub const DEFAULT_FONT_SIZE: f64 = 10.0;
