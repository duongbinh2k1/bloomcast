//! DocModel: the safe subset of a DOCX, with styles already resolved (every
//! paragraph and run carries its final properties), in points.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Word sections in order; never empty.
    pub sections: Vec<Section>,
    /// Endnote paragraphs, in reference order, printed after the last section.
    pub endnotes: Vec<Block>,
    /// Images by the virtual path the Typst source refers to.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Features outside the subset that were seen (and dropped or approximated).
    pub unsupported: BTreeSet<&'static str>,
    /// An empty paragraph in the default style: Word draws the footnote
    /// separator in one, so it sets the gap above the notes.
    pub separator: Paragraph,
}

/// A Word section: its page setup, header/footer stories and content.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub page: PageSetup,
    /// Stories of this section, those it does not name inherited from the
    /// section before (as Word does).
    pub headers: HeaderFooters,
    pub footers: HeaderFooters,
    /// How the section begins (`w:type`); the first one starts the document.
    pub start: SectionStart,
    /// `w:cols`: newspaper columns.
    pub columns: Columns,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Columns {
    pub count: usize,
    /// Space between columns in points.
    pub gap: f64,
    /// `w:sep`: a line between columns.
    pub separator: bool,
    /// Columns of unequal widths (`w:equalWidth="0"`): each column's width
    /// and the space after it, in points; empty for equal columns.
    pub unequal: Vec<(f64, f64)>,
}

impl Columns {
    /// Columns Typst lays out on the page itself (equal ones).
    pub fn page_count(&self) -> usize {
        if self.unequal.is_empty() {
            self.count
        } else {
            1
        }
    }
}

impl Default for Columns {
    /// One column; Word's default gap is 0.5".
    fn default() -> Self {
        Self {
            count: 1,
            gap: 36.0,
            separator: false,
            unequal: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SectionStart {
    #[default]
    NextPage,
    /// On the same page (Typst cannot change the page there: see the
    /// generator).
    Continuous,
    EvenPage,
    OddPage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f64,
    pub height: f64,
    pub margin_top: f64,
    pub margin_right: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
    /// Page top to the header's top (`w:pgMar/@w:header`).
    pub header_distance: f64,
    /// Page bottom to the footer's bottom (`w:pgMar/@w:footer`).
    pub footer_distance: f64,
    /// `w:titlePg`: the first page has its own header and footer.
    pub title_page: bool,
    /// `w:evenAndOddHeaders` (settings): even pages have their own.
    pub even_and_odd: bool,
    /// `w:pgNumType/@w:start`.
    pub number_start: Option<i64>,
    /// `w:defaultTabStop` (settings): the interval of the default stops.
    pub default_tab: f64,
}

/// One kind of header (or footer) per page type; `None` where the document
/// has none.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeaderFooters {
    pub default: Option<Vec<Block>>,
    pub first: Option<Vec<Block>>,
    pub even: Option<Vec<Block>>,
}

impl HeaderFooters {
    /// These stories, with the kinds they lack taken from `previous`.
    pub fn inherit(self, previous: &Self) -> Self {
        Self {
            default: self.default.or_else(|| previous.default.clone()),
            first: self.first.or_else(|| previous.first.clone()),
            even: self.even.or_else(|| previous.even.clone()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.default.is_none() && self.first.is_none() && self.even.is_none()
    }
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
            header_distance: 36.0,
            footer_distance: 36.0,
            title_page: false,
            even_and_odd: false,
            number_start: None,
            default_tab: 36.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "paragraphs are most blocks; boxing them would add an allocation each"
)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
    PageBreak,
    /// `w:br w:type="column"`.
    ColumnBreak,
    /// Paragraphs in a frame (`w:framePr`), placed apart from the text.
    Frame(Box<TextFrame>),
}

/// Consecutive paragraphs sharing one `w:framePr`. A frame anchored to the
/// text is placed from the paragraph after it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFrame {
    pub horizontal: Position,
    pub vertical: Position,
    /// `w:w`; `None` sizes the frame to its text.
    pub width: Option<f64>,
    /// `w:h` and whether it is exact (`w:hRule="exact"`) or a minimum.
    pub height: Option<(f64, bool)>,
    pub wrap: FrameWrap,
    /// Gap kept between the frame and text beside it (`w:hSpace`), and
    /// above and below it (`w:vSpace`), in points.
    pub space_x: f64,
    pub space_y: f64,
    pub drop_cap: Option<DropCap>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameWrap {
    /// Text runs beside the frame (`around`, `auto`, `tight`, `through`).
    Around,
    /// Text goes on below the frame (`notBeside`).
    NotBeside,
    /// Text runs under the frame (`none`).
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropCap {
    /// In the text, beside the first `lines` lines of the next paragraph.
    Drop { lines: u32 },
    /// In the left margin.
    Margin,
}

/// `w:framePr` as written; a style's and a paragraph's merge attribute by
/// attribute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameProps {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub height_rule: Option<String>,
    pub x: Option<f64>,
    pub x_align: Option<String>,
    pub y: Option<f64>,
    pub y_align: Option<String>,
    pub h_anchor: Option<String>,
    pub v_anchor: Option<String>,
    pub wrap: Option<String>,
    pub h_space: Option<f64>,
    pub v_space: Option<f64>,
    pub drop_cap: Option<String>,
    pub lines: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub props: ParagraphProps,
    /// Properties of the paragraph mark: size and font of an empty paragraph.
    pub mark: RunProps,
    /// List label ("1.", "•") drawn before the first line.
    pub label: Option<Box<Label>>,
    /// Floating images anchored to this paragraph (no text wrap).
    pub anchors: Vec<Anchor>,
    pub inlines: Vec<Inline>,
    /// The run with the largest font, text or not: Word sizes the line of
    /// a paragraph without text by its runs as well as its mark.
    pub tallest_run: Option<RunProps>,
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
    /// A tab character, in its run's formatting (for the leader).
    Tab(RunProps),
    LineBreak,
    /// A footnote: its reference mark goes here, its paragraphs at the
    /// bottom of the page.
    Footnote(Vec<Block>),
    /// A page number field (`PAGE`, `NUMPAGES`).
    Field {
        kind: FieldKind,
        props: RunProps,
    },
    /// A picture in the line of text.
    Image(Image),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Page,
    NumPages,
}

/// A picture: a file of `Document::files`, drawn at this size in points.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub path: String,
    pub width: f64,
    pub height: f64,
}

/// A picture or line placed relative to its paragraph, the margin or the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub content: Floating,
    pub horizontal: Position,
    pub vertical: Position,
    /// How text makes way for it; `None` when text runs over or under it.
    pub wrap: Option<Wrap>,
}

/// Text wrapping around a floating picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrap {
    pub kind: WrapKind,
    /// Space kept free around the picture (`distT`, `distB`, `distL`,
    /// `distR`), in points.
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapKind {
    /// Lines run beside the picture (square, tight and through wrapping,
    /// all drawn around the picture's rectangle).
    Square,
    /// Text stops above the picture and goes on below it.
    TopAndBottom,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Floating {
    Image(Image),
    Line(Line),
}

impl Floating {
    /// Width and height of the frame, in points.
    pub fn size(&self) -> (f64, f64) {
        match self {
            Self::Image(image) => (image.width, image.height),
            Self::Line(line) => (line.width, line.height),
        }
    }
}

/// A straight line shape across its frame (top-left to bottom-right, or
/// the other diagonal when flipped).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub width: f64,
    pub height: f64,
    /// Stroke thickness in points.
    pub stroke: f64,
    /// `RRGGBB`.
    pub color: String,
    /// Runs bottom-left to top-right.
    pub rising: bool,
}

/// One axis of an anchor's position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub from: PositionFrom,
    /// Offset in points, or an alignment within the reference.
    pub place: Placement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionFrom {
    Page,
    Margin,
    /// The text column (horizontally) or the paragraph (vertically).
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    Offset(f64),
    Start,
    Center,
    End,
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
    /// `w:keepLines`: the paragraph is not split across pages.
    pub keep_lines: Option<bool>,
    /// `w:widowControl`: no lone first or last line at a page edge. Off
    /// unless a style or the paragraph turns it on (Word's Normal template
    /// does, but the property's default is off).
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

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Column widths from `w:tblGrid`, in points.
    pub columns: Vec<f64>,
    pub rows: Vec<Row>,
    /// Rows marked as header rows (repeated on each page), counted from the top.
    pub header_rows: usize,
    /// Lines drawn by the table (`w:tblBorders`, direct or from its style).
    pub borders: TableBorders,
    /// Default cell margins (`w:tblCellMar`, direct or from the style).
    pub cell_margins: Margins,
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
    /// `w:cantSplit`: the row moves to the next page whole.
    pub cant_split: bool,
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
    /// The table's margins with this cell's `w:tcMar` over them.
    pub margins: Margins,
    pub blocks: Vec<Block>,
}

/// Cell margins in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

impl Margins {
    /// Word's default cell margins: 0.08" left and right, none above and below.
    pub const WORD: Self = Self {
        top: 0.0,
        left: 5.4,
        bottom: 0.0,
        right: 5.4,
    };

    /// These margins with the sides `over` names replaced.
    pub fn with(self, over: MarginSides) -> Self {
        Self {
            top: over.top.unwrap_or(self.top),
            left: over.left.unwrap_or(self.left),
            bottom: over.bottom.unwrap_or(self.bottom),
            right: over.right.unwrap_or(self.right),
        }
    }
}

/// The sides a `w:tblCellMar`/`w:tcMar` sets.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MarginSides {
    pub top: Option<f64>,
    pub left: Option<f64>,
    pub bottom: Option<f64>,
    pub right: Option<f64>,
}

impl MarginSides {
    /// `over` wins where it says something.
    pub fn overlay(self, over: Self) -> Self {
        Self {
            top: over.top.or(self.top),
            left: over.left.or(self.left),
            bottom: over.bottom.or(self.bottom),
            right: over.right.or(self.right),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

impl FrameProps {
    pub fn overlay(&self, over: &Self) -> Self {
        overlay!(
            self,
            over,
            [
                width,
                height,
                height_rule,
                x,
                x_align,
                y,
                y_align,
                h_anchor,
                v_anchor,
                wrap,
                h_space,
                v_space,
                drop_cap,
                lines
            ]
        )
    }

    /// Whether the frame places anything: Word flows a paragraph whose
    /// frame states only its wrapping (or a drop cap of `none`) as a plain
    /// one.
    pub fn places(&self) -> bool {
        let rest = Self {
            wrap: None,
            drop_cap: self.drop_cap.clone().filter(|d| d != "none"),
            ..self.clone()
        };
        rest != Self::default()
    }
}
