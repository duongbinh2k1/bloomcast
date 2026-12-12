//! DocModel: the safe subset of a DOCX, with styles already resolved (every
//! paragraph and run carries its final properties), in points.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub page: PageSetup,
    pub blocks: Vec<Block>,
    /// Features outside the subset that were seen (and dropped or approximated).
    pub unsupported: BTreeSet<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f64,
    pub height: f64,
    pub margin_top: f64,
    pub margin_right: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
}

impl Default for PageSetup {
    /// A4 with Word's default 1" / 1.25" margins.
    fn default() -> Self {
        Self {
            width: 595.3,
            height: 841.9,
            margin_top: 72.0,
            margin_right: 90.0,
            margin_bottom: 72.0,
            margin_left: 90.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
    PageBreak,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub props: ParagraphProps,
    /// Properties of the paragraph mark: size and font of an empty paragraph.
    pub mark: RunProps,
    /// List label ("1.", "•") drawn before the first line.
    pub label: Option<Box<Label>>,
    pub inlines: Vec<Inline>,
}

/// A list paragraph's label, already counted and formatted.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub props: RunProps,
    pub suffix: LabelSuffix,
}

/// What separates a label from the text (`w:suff`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelSuffix {
    /// Up to the hanging indent (or the next tab stop if the label is wider).
    #[default]
    Tab,
    Space,
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text {
        text: String,
        props: RunProps,
    },
    Tab,
    LineBreak,
    /// A footnote: its reference mark goes here, its paragraphs at the
    /// bottom of the page.
    Footnote(Vec<Block>),
}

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
    /// Tab stop positions from the left indent, in points (clear stops removed).
    pub tabs: Option<Vec<TabStop>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabStop {
    pub position: f64,
    pub kind: TabKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Center,
    Right,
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

macro_rules! overlay {
    ($base:expr, $over:expr, [$($field:ident),*]) => {{
        let mut merged = $base.clone();
        $(if $over.$field.is_some() { merged.$field = $over.$field.clone(); })*
        merged
    }};
}

impl ParagraphProps {
    /// `over` wins where it says something.
    pub fn overlay(&self, over: &Self) -> Self {
        overlay!(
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
                tabs
            ]
        )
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

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Column widths from `w:tblGrid`, in points.
    pub columns: Vec<f64>,
    pub rows: Vec<Row>,
    /// Rows marked as header rows (repeated on each page), counted from the top.
    pub header_rows: usize,
    /// Lines drawn by the table (`w:tblBorders`, direct or from its style).
    pub borders: TableBorders,
    /// Left/right cell padding, in points.
    pub cell_padding: f64,
    pub align: Align,
    /// `w:tblInd`: distance from the left margin to the table's left edge,
    /// in points; negative pulls the table into the margin.
    pub indent: f64,
}

/// Which of a table's lines are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TableBorders {
    pub top: bool,
    pub left: bool,
    pub bottom: bool,
    pub right: bool,
    pub inside_h: bool,
    pub inside_v: bool,
}

impl TableBorders {
    pub const ALL: Self = Self {
        top: true,
        left: true,
        bottom: true,
        right: true,
        inside_h: true,
        inside_v: true,
    };

    pub fn any(&self) -> bool {
        *self != Self::default()
    }
}

/// A cell's own border overrides (`w:tcBorders`); `None` keeps the table's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellBorders {
    pub top: Option<bool>,
    pub left: Option<bool>,
    pub bottom: Option<bool>,
    pub right: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Minimum height in points.
    pub min_height: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// First grid column the cell occupies.
    pub column: usize,
    pub col_span: usize,
    pub row_span: usize,
    /// `RRGGBB`.
    pub fill: Option<String>,
    pub valign: CellAlign,
    pub borders: CellBorders,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlign {
    #[default]
    Top,
    Center,
    Bottom,
}
