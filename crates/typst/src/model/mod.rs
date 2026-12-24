//! DocModel: the safe subset of a DOCX, with styles already resolved (every
//! paragraph and run carries its final properties), in points.

use std::collections::{BTreeMap, BTreeSet};

macro_rules! overlay {
    ($base:expr, $over:expr, [$($field:ident),*]) => {{
        let mut merged = $base.clone();
        $(if $over.$field.is_some() { merged.$field = $over.$field.clone(); })*
        merged
    }};
}

mod drawing;
mod props;
mod table;

pub use drawing::*;
pub use props::*;
pub use table::*;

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
    /// `w:top` is negative: the margin stays as it is under a taller header,
    /// which then prints over the text.
    pub exact_top: bool,
    /// The same for `w:bottom` and the footer.
    pub exact_bottom: bool,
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
    pub default: Option<Story>,
    pub first: Option<Story>,
    pub even: Option<Story>,
}

/// The content of a header or footer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Story {
    pub blocks: Vec<Block>,
    /// Its height in points, measured before layout when it may not fit
    /// its margin; `None` when it does.
    pub height: Option<f64>,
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

    /// The stories pages set up as `page` show.
    pub fn shown_mut(&mut self, page: &PageSetup) -> impl Iterator<Item = &mut Story> {
        let first = self.first.as_mut().filter(|_| page.title_page);
        let even = self.even.as_mut().filter(|_| page.even_and_odd);
        self.default.iter_mut().chain(first).chain(even)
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
            exact_top: false,
            exact_bottom: false,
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
    /// A shape in the line of text.
    Shape(Shape),
    /// A horizontal rule on a line of its own.
    Rule(Rule),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Page,
    NumPages,
}
