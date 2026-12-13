//! What a rich-text value says, independent of HTML and of WordprocessingML.

/// Character formatting from the HTML elements around a piece of text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// A checked `http(s):` or `mailto:` address.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Inline {
    Text(String, Style),
    Break,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ParaKind {
    #[default]
    Body,
    /// `h1`–`h3`.
    Heading(u8),
    /// A list item: its number among its list's items (from 1) and its
    /// nesting level (from 0).
    Item {
        ordered: bool,
        number: usize,
        level: usize,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Para {
    pub kind: ParaKind,
    pub inlines: Vec<Inline>,
}

/// Rows of cells, each cell a list of paragraphs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Table {
    pub rows: Vec<Vec<Vec<Para>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Para(Para),
    Table(Table),
}
