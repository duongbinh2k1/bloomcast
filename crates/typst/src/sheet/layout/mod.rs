//! Workbook → Typst markup, laid out the way Excel prints a sheet: the
//! print area (or the used range) at the sheet's scale or fit-to-page,
//! columns split across pages left to right, rows flowing down with title
//! rows repeated, manual page breaks, cells as table cells with their
//! fills, borders, alignment, fonts and number formats; text that does not
//! wrap runs over empty neighbours and is clipped by full ones.
//!
//! The pieces: `breaks` cuts a sheet into pages, `page_setup` writes each
//! sheet's page and its header and footer, `table` writes a block of rows
//! as a table, `cell` one table cell, `text` a cell's text, `charts` the
//! charts drawn over cells, `headings` the row numbers and column letters
//! printed around them, and `fit` the rows measured before layout.

mod breaks;
mod cell;
mod drawings;
mod fit;
mod headings;
mod page_setup;
mod table;
mod text;

use std::collections::{BTreeSet, HashMap};

pub use fit::{FitRow, rows_to_fit};

use super::area::{print_blocks, prints_something};
use super::formula::Evaluator;
use super::{Sheet, Workbook};
use crate::fonts::FontSet;
use headings::{Headings, headings};

pub struct Generated {
    pub source: String,
    /// Pictures the markup uses, by virtual path.
    pub files: crate::slides::Files,
    /// Fonts replaced by another family (`from → to`).
    pub substitutions: BTreeSet<String>,
    pub approximations: BTreeSet<&'static str>,
    pub unsupported: BTreeSet<&'static str>,
    /// Where the source can be cut into parts laid out on their own, in
    /// order (the first at 0).
    pub cuts: Vec<Cut>,
    /// Whether a header or footer shows page numbers.
    pub page_numbers: bool,
}

/// A place the source can be cut: the next part starts on a new page.
#[derive(Debug, Clone)]
pub struct Cut {
    /// Byte offset in `source`.
    pub at: usize,
    /// Page set-up the part needs ahead of it: `None` when it starts a
    /// sheet, whose set-up it holds.
    pub setup: Option<String>,
    /// The page number the part starts its sheet at, when the sheet sets
    /// its first page number.
    pub first_number: Option<i64>,
    /// The part is a page planned ahead: it takes exactly one page.
    pub planned: bool,
}

/// The preamble every part of a workbook's source starts with. Rows never
/// break across pages, as in Excel.
pub const PREAMBLE: &str = "#set text(top-edge: \"ascender\", bottom-edge: \"descender\", hyphenate: false, lang: \"en\")\n\
     #set par(leading: 0pt, spacing: 0pt, justify: false)\n\
     #set block(spacing: 0pt)\n\
     #set table.cell(breakable: false)\n";

/// Markup for the number of the last page, written in headers and footers;
/// a part laid out on its own has it replaced by the number.
pub const LAST_PAGE: &str = "#context counter(page).final().first()";

/// Space between a cell's border and its text, points.
const PAD_X: f64 = 1.5;
const PAD_Y: f64 = 0.75;
/// One indent level.
const INDENT: f64 = 7.5;

/// `paginate`: cut tables into a table a page where row heights allow
/// (see `Gen::plan_pages`), leaving out pages that print nothing.
pub fn generate(book: &Workbook, fonts: &FontSet, paginate: bool) -> Generated {
    let mut g = Gen::new(book, fonts, paginate);
    g.out.push_str(PREAMBLE);
    for index in 0..book.sheets.len() {
        g.sheet(index);
    }
    if g.pages == 0 {
        // Nothing to print: one blank page, as a PDF needs a page.
        g.out.push_str("#box()\n");
    }
    Generated {
        source: g.out,
        files: g.files,
        substitutions: g.substitutions,
        approximations: g.approximations,
        unsupported: g.unsupported,
        cuts: g.cuts,
        page_numbers: g.page_numbers,
    }
}

/// Something drawn over a cell: its offset (scaled points) and markup.
type Overlay = (f64, f64, String);

struct Gen<'a> {
    book: &'a Workbook,
    paginate: bool,
    fonts: &'a FontSet,
    out: String,
    /// Pictures drawings use, by virtual path.
    files: crate::slides::Files,
    substitutions: BTreeSet<String>,
    approximations: BTreeSet<&'static str>,
    unsupported: BTreeSet<&'static str>,
    evaluator: Evaluator<'a, Workbook>,
    /// Drawings to draw from a cell: (sheet, row, column) of the table
    /// cell they start in → their offset from it and markup.
    overlays: HashMap<(usize, u32, u32), Vec<Overlay>>,
    /// Blocks of pages written so far.
    pages: usize,
    /// Height of one line of text per font name, in em.
    /// (By font name, "" for the default.)
    line_heights: HashMap<String, f64>,
    cuts: Vec<Cut>,
    /// The current `#set page(…)` line.
    setup: String,
    /// Where the sheet being written starts, until its first table, and
    /// the page number it starts at, if it sets one.
    sheet_start: Option<(usize, Option<i64>)>,
    page_numbers: bool,
}

/// What one block of a sheet prints: a page planned ahead, or a table
/// Typst breaks into pages.
struct Page<'p> {
    cols: &'p [u32],
    rows: &'p [u32],
    /// Every row keeps its stored height (see `Gen::keeps_heights`).
    fixed: bool,
    /// The rows were planned to fill one page (see `Gen::plan_pages`).
    planned: bool,
    headings: Option<Headings>,
}

/// What a table prints: its columns, title rows and body rows.
struct Block<'s> {
    index: usize,
    sheet: &'s Sheet,
    cols: Vec<u32>,
    /// Every row keeps its stored height (see `Gen::keeps_heights`).
    fixed: bool,
    header: Vec<u32>,
    /// `header` then the body rows: the table's rows by position.
    all_rows: Vec<u32>,
    scale: f64,
    /// Row numbers printed to the left of the cells.
    headings: Option<Headings>,
    /// Column letters printed above them (on the page's first table).
    letters: bool,
}

/// A page's rows sorted by where they print: those above the title rows,
/// the title rows repeated on every page, and the body.
struct TitledRows {
    before: Vec<u32>,
    header: Vec<u32>,
    body: Vec<u32>,
}

impl<'a> Gen<'a> {
    fn new(book: &'a Workbook, fonts: &'a FontSet, paginate: bool) -> Self {
        Gen {
            book,
            fonts,
            paginate,
            out: String::new(),
            files: crate::slides::Files::new(),
            substitutions: BTreeSet::new(),
            approximations: book.approximations.clone(),
            unsupported: book.unsupported.clone(),
            evaluator: Evaluator::new(book),
            pages: 0,
            line_heights: HashMap::new(),
            cuts: Vec::new(),
            setup: String::new(),
            sheet_start: None,
            page_numbers: false,
            overlays: HashMap::new(),
        }
    }

    /// The family a font name is printed with, noting a substitution.
    fn family(&mut self, name: Option<&str>) -> String {
        let (family, substituted) = self.fonts.resolve(name);
        if substituted && let Some(name) = name {
            self.substitutions.insert(format!("{name} → {family}"));
        }
        family
    }

    fn sheet(&mut self, index: usize) {
        let sheet = &self.book.sheets[index];
        let page = sheet.page;
        let blocks = print_blocks(self.book, sheet);
        if blocks.is_empty() {
            return;
        }
        let scale = self.sheet_scale(sheet, &blocks);
        let headings = headings(self.book, sheet, &blocks);
        let start = self.out.len();
        self.page_setup(sheet);
        self.sheet_start = Some((start, page.first_page_number));
        if page.center_vertically {
            self.approximations.insert("vertical-centring");
        }
        for (cols, rows) in &blocks {
            self.print_block(index, sheet, cols, rows, scale, headings);
        }
    }

    /// One print area (or the used range) of a sheet, page by page.
    fn print_block(
        &mut self,
        index: usize,
        sheet: &Sheet,
        cols: &[u32],
        rows: &[u32],
        s: f64,
        headings: Option<Headings>,
    ) {
        let page = sheet.page;
        let row_numbers = headings.map_or(0.0, |h| h.width * s);
        let avail_w = (page.width - page.left - page.right - row_numbers).max(36.0);
        let groups = breaks::column_groups(sheet, cols, s, avail_w);
        if page.over_then_down && groups.len() > 1 {
            self.approximations.insert("page-order");
        }
        let letters = headings.map_or(0.0, |h| h.height * s);
        let chunks = self.row_pages(sheet, cols, rows, s, letters);
        for group in &groups {
            for (pages, fixed, planned) in &chunks {
                for rows in pages {
                    if !prints_something(self.book, sheet, group, rows) {
                        continue;
                    }
                    let page = Page {
                        cols: group,
                        rows,
                        fixed: *fixed,
                        planned: *planned,
                        headings,
                    };
                    self.block(index, sheet, &page, s);
                }
            }
        }
    }

    /// One page of a sheet, as a table (two when rows above the title rows
    /// print on it), centred when the sheet asks.
    fn block(&mut self, index: usize, sheet: &Sheet, page: &Page<'_>, scale: f64) {
        self.start_page(page.planned);
        let TitledRows {
            before,
            header,
            body,
        } = split_title_rows(sheet, page.rows);
        let centred = sheet.page.center_horizontally;
        if centred {
            self.out.push_str("#align(center)[\n");
        }
        // Column letters head the page: over the rows above the title rows
        // when they print first.
        let rows_above = !before.is_empty();
        if rows_above {
            let block = Block {
                index,
                sheet,
                cols: page.cols.to_vec(),
                fixed: page.fixed,
                header: Vec::new(),
                all_rows: before,
                scale,
                headings: page.headings,
                letters: page.headings.is_some(),
            };
            self.table(&block);
        }
        if !header.is_empty() || !body.is_empty() {
            let block = Block {
                index,
                sheet,
                cols: page.cols.to_vec(),
                fixed: page.fixed,
                all_rows: header.iter().chain(&body).copied().collect(),
                header,
                scale,
                headings: page.headings,
                letters: page.headings.is_some() && !rows_above,
            };
            self.table(&block);
        }
        if centred {
            self.out.push_str("]\n");
        }
    }

    /// Notes where the page starts as a cut, and breaks the page after the
    /// last one.
    fn start_page(&mut self, planned: bool) {
        let cut = match self.sheet_start.take() {
            Some((at, first_number)) => Cut {
                at,
                setup: None,
                first_number,
                planned,
            },
            None => Cut {
                at: self.out.len(),
                setup: Some(self.setup.clone()),
                first_number: None,
                planned,
            },
        };
        self.cuts.push(cut);
        if self.pages > 0 {
            self.out.push_str("#pagebreak(weak: true)\n");
        }
        self.pages += 1;
    }
}

/// A page's rows around the sheet's title rows, printed at the top of
/// every page of the block: a page starting after them repeats them; one
/// holding them prints them in place, with the rows above them first.
fn split_title_rows(sheet: &Sheet, rows: &[u32]) -> TitledRows {
    let whole = |header: Vec<u32>| TitledRows {
        before: Vec::new(),
        header,
        body: rows.to_vec(),
    };
    let Some((t0, t1)) = sheet.title_rows else {
        return whole(Vec::new());
    };
    let titles = title_rows(sheet);
    let first = rows.first().copied().unwrap_or(0);
    if titles.is_empty() || first > t1 {
        return whole(titles);
    }
    if !rows.iter().any(|r| (t0..=t1).contains(r)) {
        return whole(Vec::new());
    }
    let pick = |keep: &dyn Fn(u32) -> bool| rows.iter().copied().filter(|r| keep(*r)).collect();
    TitledRows {
        before: pick(&|r| r < t0),
        header: pick(&|r| (t0..=t1).contains(&r)),
        body: pick(&|r| r > t1),
    }
}

/// The sheet's title rows that are not hidden.
fn title_rows(sheet: &Sheet) -> Vec<u32> {
    sheet
        .title_rows
        .map(|(t0, t1)| (t0..=t1).filter(|r| !sheet.row(*r).hidden).collect())
        .unwrap_or_default()
}

/// Height of a row as Excel stores it, points.
fn row_height(sheet: &Sheet, row: u32) -> f64 {
    sheet.row(row).height.unwrap_or(sheet.default_row)
}
