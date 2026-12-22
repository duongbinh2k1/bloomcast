//! Spreadsheets to PDF (ADR 0007 step 3): a rendered XLSX → workbook model
//! (cells with computed formulas, resolved formats, page setup) → Typst
//! markup laid out as Excel prints it → PDF, in process.
//!
//! What this path cannot print as Excel would (some charts and drawings,
//! most conditional formats, fractions, unknown functions…) is
//! reported in `Workbook::unsupported`, so `engine=auto` hands the file to
//! LibreOffice.

mod area;
mod conditional;
pub(crate) mod drawing;
pub(crate) mod fit;
mod formula;
mod hf;
pub(crate) mod layout;
pub(crate) mod numfmt;
mod pages;
pub(crate) mod parts;
mod read;
pub(crate) mod style;
mod tables;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use formula::{Book, Evaluator, Expr, Value};
use style::{Format, Styles};

use crate::Error;
use crate::drawingml::Theme;
use crate::fonts::FontSet;

pub use layout::Generated;

/// A rectangle of cells, inclusive, zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Area {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

impl Area {
    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.top..=self.bottom).contains(&row) && (self.left..=self.right).contains(&col)
    }

    /// `A1:C3` or `A1` (with or without `$`).
    pub fn parse(text: &str) -> Option<Self> {
        let (a, b) = text.split_once(':').unwrap_or((text, text));
        let (r0, c0) = formula::cell_ref(a)?;
        let (r1, c1) = formula::cell_ref(b)?;
        Some(Self {
            top: r0.min(r1),
            left: c0.min(c1),
            bottom: r0.max(r1),
            right: c0.max(c1),
        })
    }
}

/// A rich-text run of a shared string: its text and its `rPr`.
#[derive(Debug, Clone)]
pub struct Run {
    pub text: String,
    pub props: Option<crate::xml::Element>,
}

#[derive(Debug, Clone)]
pub struct Cell {
    /// Index into `Styles::formats`.
    pub style: usize,
    /// The stored value, or after `evaluate` the formula's result.
    pub value: Value,
    pub formula: Option<Expr>,
    /// The array formula spread over this cell, if any (its formula is in
    /// the anchor cell).
    pub array: Option<formula::ArrayCell>,
    /// Rich text (several runs with their own fonts).
    pub runs: Option<Vec<Run>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RowProps {
    /// Points.
    pub height: Option<f64>,
    pub custom: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ColProps {
    /// Points.
    pub width: f64,
    pub hidden: bool,
}

#[derive(Debug, Clone)]
pub enum RuleKind {
    /// `cellIs`: the cell's value against one or two formulas.
    CellIs {
        operator: String,
        formulas: Vec<String>,
    },
    /// `expression`: a formula written for the top-left cell of the range.
    Expression(String),
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub kind: RuleKind,
    pub dxf: Option<usize>,
    pub priority: i64,
    pub stop: bool,
}

#[derive(Debug, Clone)]
pub struct Conditional {
    pub areas: Vec<Area>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// Points.
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub header: f64,
    pub footer: f64,
    /// Percent.
    pub scale: f64,
    /// `fitToWidth`/`fitToHeight` pages when fit-to-page is on (0 = any).
    pub fit: Option<(u32, u32)>,
    pub first_page_number: Option<i64>,
    pub over_then_down: bool,
    pub center_horizontally: bool,
    pub center_vertically: bool,
    pub grid_lines: bool,
    /// Row numbers and column letters printed around the cells.
    pub headings: bool,
}

impl Default for Page {
    fn default() -> Self {
        // Letter, Excel's "Normal" margins.
        Self {
            width: 612.0,
            height: 792.0,
            left: 0.7 * 72.0,
            right: 0.7 * 72.0,
            top: 0.75 * 72.0,
            bottom: 0.75 * 72.0,
            header: 0.3 * 72.0,
            footer: 0.3 * 72.0,
            scale: 100.0,
            fit: None,
            first_page_number: None,
            over_then_down: false,
            center_horizontally: false,
            center_vertically: false,
            grid_lines: false,
            headings: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    pub visible: bool,
    pub cols: BTreeMap<u32, ColProps>,
    /// Width of a column without its own, points.
    pub default_col: f64,
    pub rows: BTreeMap<u32, RowProps>,
    /// Height of a row without its own, points.
    pub default_row: f64,
    pub cells: BTreeMap<(u32, u32), Cell>,
    pub merges: Vec<Area>,
    pub conditionals: Vec<Conditional>,
    pub page: Page,
    pub print_areas: Vec<Area>,
    /// Rows printed at the top of every page.
    pub title_rows: Option<(u32, u32)>,
    /// Page breaks before these rows and columns.
    pub row_breaks: BTreeSet<u32>,
    pub col_breaks: BTreeSet<u32>,
    pub header: Option<String>,
    pub footer: Option<String>,
    /// Charts, pictures and shapes anchored to the sheet's cells.
    pub drawings: Vec<drawing::SheetDrawing>,
    /// First and last row of the sheet's filter (`<autoFilter>`).
    pub filter: Option<(u32, u32)>,
    /// Formatted tables with a style.
    pub tables: Vec<tables::TableLook>,
}

impl Sheet {
    pub fn col(&self, col: u32) -> ColProps {
        self.cols.get(&col).copied().unwrap_or(ColProps {
            width: self.default_col,
            hidden: false,
        })
    }

    pub fn row(&self, row: u32) -> RowProps {
        self.rows.get(&row).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub styles: Styles,
    pub theme: Theme,
    /// The theme as shapes use it (fonts, line and fill styles).
    pub design: std::sync::Arc<crate::drawingml::Design>,
    pub date1904: bool,
    /// Defined names: (name lowercased, local sheet) → formula text.
    pub names: HashMap<(String, Option<usize>), String>,
    /// Tables of every worksheet, for table references.
    pub tables: Vec<formula::Table>,
    /// The widest digit of the Normal style's font, in pixels at 96 dpi:
    /// the unit of column widths.
    pub digit_width: f64,
    /// When `TODAY()` and `NOW()` are, in seconds since the Unix epoch (UTC).
    pub now: i64,
    /// Every formula is computed and its value stored in its cell.
    pub evaluated: bool,
    pub unsupported: BTreeSet<&'static str>,
    pub approximations: BTreeSet<&'static str>,
    /// Why formulas made the workbook `formulas`: the first few distinct
    /// reasons (a function, a reference, a formula that cannot be read).
    pub formula_problems: Vec<String>,
}

impl Workbook {
    /// The format of cell `(row, col)` of sheet `index` with style `style`,
    /// with the style of a table it is in under it.
    pub fn cell_format(&self, index: usize, style: usize, row: u32, col: u32) -> Cow<'_, Format> {
        let format = self.styles.format(style);
        let table = self
            .sheets
            .get(index)
            .and_then(|s| s.tables.iter().find_map(|t| t.dxf(row, col)));
        match table {
            Some(dxf) => Cow::Owned(tables::under(format, self.styles.format(0), &dxf)),
            None => Cow::Borrowed(format),
        }
    }
}

impl Book for Workbook {
    fn sheet(&self, name: &str) -> Option<usize> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
    }

    fn value(&self, sheet: usize, row: u32, col: u32) -> Value {
        self.sheets
            .get(sheet)
            .and_then(|s| s.cells.get(&(row, col)))
            .map_or(Value::Empty, |c| c.value.clone())
    }

    fn formula(&self, sheet: usize, row: u32, col: u32) -> Option<&Expr> {
        self.sheets
            .get(sheet)?
            .cells
            .get(&(row, col))?
            .formula
            .as_ref()
    }

    fn content(&self, sheet: usize, row: u32, col: u32) -> formula::Content<'_> {
        use formula::Content;
        let Some(cell) = self
            .sheets
            .get(sheet)
            .and_then(|s| s.cells.get(&(row, col)))
        else {
            return Content::Value(Value::Empty);
        };
        match (&cell.array, &cell.formula) {
            _ if self.evaluated => Content::Value(cell.value.clone()),
            (Some(array), _) => Content::Array(*array),
            (None, Some(formula)) => Content::Formula(formula),
            (None, None) => Content::Value(cell.value.clone()),
        }
    }

    fn name(&self, name: &str, sheet: usize) -> Option<&str> {
        let key = name.to_lowercase();
        self.names
            .get(&(key.clone(), Some(sheet)))
            .or_else(|| self.names.get(&(key, None)))
            .map(String::as_str)
    }

    fn extent(&self, sheet: usize) -> (u32, u32) {
        let Some(s) = self.sheets.get(sheet) else {
            return (0, 0);
        };
        let row = s.cells.keys().map(|k| k.0).max().unwrap_or(0);
        let col = s.cells.keys().map(|k| k.1).max().unwrap_or(0);
        (row, col)
    }

    fn date1904(&self) -> bool {
        self.date1904
    }

    fn table(&self, name: &str) -> Option<&formula::Table> {
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }

    fn table_at(&self, sheet: usize, row: u32, col: u32) -> Option<&formula::Table> {
        self.tables
            .iter()
            .find(|t| t.sheet == sheet && t.contains(row, col))
    }

    fn computed(&self) -> bool {
        self.evaluated
    }

    fn row_state(&self, sheet: usize, row: u32) -> formula::RowState {
        let Some(s) = self.sheets.get(sheet) else {
            return formula::RowState::Shown;
        };
        if !s.row(row).hidden {
            return formula::RowState::Shown;
        }
        let in_filter = s.filter.is_some_and(|(a, b)| (a..=b).contains(&row))
            || self
                .tables
                .iter()
                .any(|t| t.sheet == sheet && t.filtered && (t.rows.0..=t.rows.1).contains(&row));
        if in_filter {
            formula::RowState::Filtered
        } else {
            formula::RowState::Hidden
        }
    }

    fn now(&self) -> f64 {
        // Days since 1970-01-01, which is serial 25569 (24107 from 1904).
        let epoch = if self.date1904 { 24_107.0 } else { 25_569.0 };
        epoch + self.now as f64 / 86_400.0
    }
}

/// Distinct reasons kept in [`Workbook::formula_problems`].
const MAX_FORMULA_PROBLEMS: usize = 8;

impl Workbook {
    /// Marks the workbook `formulas` and keeps why, once per reason.
    pub(crate) fn formula_problem(&mut self, reason: String) {
        self.unsupported.insert("formulas");
        if self.formula_problems.len() < MAX_FORMULA_PROBLEMS
            && !self.formula_problems.contains(&reason)
        {
            self.formula_problems.push(reason);
        }
    }

    /// Computes every formula; one the evaluator does not know makes the
    /// workbook unsupported, and the next ones are still tried to tell why.
    fn evaluate(&mut self) {
        let mut results = Vec::new();
        let mut problems = Vec::new();
        {
            let mut evaluator = Evaluator::new(&*self);
            'sheets: for (index, sheet) in self.sheets.iter().enumerate() {
                for (&(row, col), cell) in &sheet.cells {
                    if cell.formula.is_none() && cell.array.is_none() {
                        continue;
                    }
                    match evaluator.cell(index, row, col) {
                        Ok(value) => results.push((index, row, col, value)),
                        Err(formula::Unsupported(reason)) => {
                            if !problems.contains(&reason) {
                                problems.push(reason);
                            }
                            if problems.len() >= MAX_FORMULA_PROBLEMS {
                                break 'sheets;
                            }
                        }
                    }
                }
            }
        }
        if !problems.is_empty() {
            for reason in problems {
                self.formula_problem(reason);
            }
            return;
        }
        for (index, row, col, value) in results {
            if let Some(cell) = self.sheets[index].cells.get_mut(&(row, col)) {
                cell.value = value;
            }
        }
        self.evaluated = true;
    }
}

/// Reads an XLSX into the model, formulas computed with `TODAY()` now.
pub fn read(xlsx: &[u8], fonts: &FontSet) -> Result<Workbook, Error> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    read_at(xlsx, fonts, now)
}

/// Reads an XLSX into the model, formulas computed with `TODAY()` and
/// `NOW()` at `now` (seconds since the Unix epoch, UTC).
pub fn read_at(xlsx: &[u8], fonts: &FontSet, now: i64) -> Result<Workbook, Error> {
    let mut workbook = read::workbook(xlsx, fonts)?;
    workbook.now = now;
    workbook.evaluate();
    Ok(workbook)
}

/// The Typst source for a workbook.
/// `paginate`: tables are cut into one table a page where their rows'
/// heights allow it, so the pages can be laid out in parallel (see
/// `parts`) and blank ones left out, as Excel does; otherwise Typst breaks
/// them into pages.
pub fn generate(workbook: &Workbook, fonts: &FontSet, paginate: bool) -> Generated {
    layout::generate(workbook, fonts, paginate)
}

/// Cells a workbook prints, on every page.
pub fn printed_cells(workbook: &Workbook) -> usize {
    area::printed_cells(workbook)
}

/// What a spreadsheet feature name means, for template authors.
pub fn describe(feature: &str) -> Option<&'static str> {
    Some(match feature {
        "drawings" => {
            "a chart sheet, or a drawing on a worksheet that is not a picture, shape or chart"
        }
        "formulas" => "a formula with a function or reference the Typst backend cannot compute",
        "number-formats" => {
            "a number format the Typst backend cannot show (fractions, other calendars)"
        }
        "conditional-formats" => {
            "a conditional format other than a cell value or formula rule (colour scales, data bars, icons…)"
        }
        "table-styles" => {
            "a table style the Typst backend cannot follow (one the workbook names but does not define, banded rows with hidden rows, very many tables)"
        }
        "header-fields" => "a picture in a header or footer",
        "header-variants" => "a different first-page or even-page header or footer",
        "rotated-text" => "rotated or vertical text in a cell",
        _ => return None,
    })
}
