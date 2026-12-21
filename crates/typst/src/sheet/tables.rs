//! Formatted tables (Insert → Table): the look their table style gives
//! their cells. The table parts themselves are read in `read/tables.rs`.
//!
//! A table style is a list of differential formats by part of the table
//! (whole table, stripes, first and last column, header and total rows…).
//! Custom styles are in `styles.xml`; Excel's 60 built-in styles are not
//! written into the workbook, so they come from `data/table-styles.bin`
//! (ECMA-376 Part 1's `presetTableStyles.xml`, © Ecma International, as
//! carried by Apache POI under Apache-2.0; made by
//! `data/compact_table_styles.py`), read once on first use.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, OnceLock};

use super::formula;
use super::style::{Dxf, Edge, Format, builtin_format, dxf};
use crate::drawingml::Theme;
use crate::xml::{self, Element};

/// Widest stripe a table style may ask for (Excel offers 1 to 9).
const MAX_STRIPE: u32 = 9;

static PRESETS: &[u8] = include_bytes!("../../data/table-styles.bin");

/// The parts of a table a style formats, in the order Excel layers them:
/// a later part's format goes over an earlier one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    WholeTable,
    FirstColumnStripe,
    SecondColumnStripe,
    FirstRowStripe,
    SecondRowStripe,
    LastColumn,
    FirstColumn,
    HeaderRow,
    TotalRow,
    FirstHeaderCell,
    LastHeaderCell,
    FirstTotalCell,
    LastTotalCell,
}

impl Part {
    fn from_type(name: &str) -> Option<Self> {
        Some(match name {
            "wholeTable" => Self::WholeTable,
            "firstColumnStripe" => Self::FirstColumnStripe,
            "secondColumnStripe" => Self::SecondColumnStripe,
            "firstRowStripe" => Self::FirstRowStripe,
            "secondRowStripe" => Self::SecondRowStripe,
            "lastColumn" => Self::LastColumn,
            "firstColumn" => Self::FirstColumn,
            "headerRow" => Self::HeaderRow,
            "totalRow" => Self::TotalRow,
            "firstHeaderCell" => Self::FirstHeaderCell,
            "lastHeaderCell" => Self::LastHeaderCell,
            "firstTotalCell" => Self::FirstTotalCell,
            "lastTotalCell" => Self::LastTotalCell,
            // Pivot table parts.
            _ => return None,
        })
    }
}

/// A table style: the format of each part it sets, the last layered part
/// first, and how many rows (columns) each stripe spans.
#[derive(Debug, Default)]
pub struct TableStyle {
    parts: Vec<(Part, Dxf)>,
    row_stripes: (u32, u32),
    col_stripes: (u32, u32),
}

impl TableStyle {
    /// `<tableStyle>`, its `dxfId`s looked up by `format`; `None` when one
    /// names no format.
    fn read(style: &Element, format: impl Fn(usize) -> Option<Dxf>) -> Option<Self> {
        let mut out = Self {
            row_stripes: (1, 1),
            col_stripes: (1, 1),
            ..Self::default()
        };
        for element in style.elements().filter(|e| e.name == "tableStyleElement") {
            let Some(part) = element.attr("type").and_then(Part::from_type) else {
                continue;
            };
            let size = element
                .attr("size")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1)
                .clamp(1, MAX_STRIPE);
            match part {
                Part::FirstRowStripe => out.row_stripes.0 = size,
                Part::SecondRowStripe => out.row_stripes.1 = size,
                Part::FirstColumnStripe => out.col_stripes.0 = size,
                Part::SecondColumnStripe => out.col_stripes.1 = size,
                _ => {}
            }
            // A part without `dxfId` formats nothing.
            if let Some(id) = element.attr("dxfId") {
                let dxf = id.parse().ok().and_then(&format)?;
                out.parts.push((part, dxf));
            }
        }
        out.parts.sort_by_key(|(part, _)| std::cmp::Reverse(*part));
        Some(out)
    }
}

/// The workbook's table styles by name: its own, and the built-in ones it
/// names, read once each.
pub struct TableStyles<'a> {
    named: HashMap<String, Option<Arc<TableStyle>>>,
    theme: &'a Theme,
}

impl<'a> TableStyles<'a> {
    /// The custom styles of `styles.xml`, their formats taken from `dxfs`.
    pub fn read(styles: Option<&Element>, dxfs: &[Dxf], theme: &'a Theme) -> Self {
        let named = styles
            .and_then(|s| s.child("tableStyles"))
            .into_iter()
            .flat_map(|t| t.elements().filter(|e| e.name == "tableStyle"))
            .filter(|s| s.attr("table") != Some("0"))
            .filter_map(|s| {
                let style = TableStyle::read(s, |id| dxfs.get(id).cloned());
                Some((s.attr("name")?.to_string(), style.map(Arc::new)))
            })
            .collect();
        Self { named, theme }
    }

    /// The style `name`: the workbook's own, else Excel's built-in one;
    /// `None` when neither defines it or it cannot be read.
    pub fn get(&mut self, name: &str) -> Option<Arc<TableStyle>> {
        let theme = self.theme;
        self.named
            .entry(name.to_string())
            .or_insert_with(|| builtin(name, theme).map(Arc::new))
            .clone()
    }
}

/// A built-in style, its colours from `theme`; its `dxfId`s count from one.
fn builtin(name: &str, theme: &Theme) -> Option<TableStyle> {
    static ROOT: OnceLock<Option<Element>> = OnceLock::new();
    let root = ROOT
        .get_or_init(|| {
            let mut text = Vec::new();
            // Built into the binary: it reads, or the build is broken.
            flate2::read::DeflateDecoder::new(PRESETS)
                .read_to_end(&mut text)
                .ok()?;
            xml::parse("table-styles.bin", &text).ok()
        })
        .as_ref()?;
    let preset = root.child(name)?;
    let number = |id: u32| builtin_format(id).to_string();
    let dxfs: Vec<Dxf> = preset
        .child("dxfs")?
        .elements()
        .map(|d| dxf(d, theme, &number))
        .collect();
    let style = preset.child("tableStyle")?;
    TableStyle::read(style, |id| {
        id.checked_sub(1).and_then(|i| dxfs.get(i)).cloned()
    })
}

/// The optional parts of its style a table shows (`<tableStyleInfo>`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Shown {
    pub first_column: bool,
    pub last_column: bool,
    pub row_stripes: bool,
    pub column_stripes: bool,
}

/// A table on a sheet with the style its cells take.
#[derive(Debug, Clone)]
pub struct TableLook {
    pub area: super::Area,
    header_rows: u32,
    totals_rows: u32,
    shown: Shown,
    style: Arc<TableStyle>,
}

/// Rows or columns `(first, last)` of a range.
type Span = (u32, u32);

impl TableLook {
    pub fn new(table: &formula::Table, style: Arc<TableStyle>, shown: Shown) -> Self {
        Self {
            area: super::Area {
                top: table.rows.0,
                left: table.cols.0,
                bottom: table.rows.1,
                right: table.cols.1,
            },
            header_rows: table.header_rows,
            totals_rows: table.totals_rows,
            shown,
            style,
        }
    }

    /// Rows between the header and the totals; `None` when they meet.
    fn body(&self) -> Option<Span> {
        let a = self.area;
        let start = a.top.checked_add(self.header_rows)?;
        let end = a.bottom.checked_sub(self.totals_rows)?;
        (start <= end).then_some((start, end))
    }

    /// Whether the style bands rows some of which are hidden: Excel bands
    /// the rows it shows, which this backend does not follow.
    pub fn bands_hidden_rows(&self, sheet: &super::Sheet) -> bool {
        self.shown.row_stripes
            && self
                .body()
                .is_some_and(|(start, end)| sheet.rows.range(start..=end).any(|(_, r)| r.hidden))
    }

    /// The format the style gives cell `(row, col)`, its borders those of
    /// the cell's own four edges; `None` outside the table.
    pub fn dxf(&self, row: u32, col: u32) -> Option<Dxf> {
        let a = self.area;
        if !a.contains(row, col) {
            return None;
        }
        let rows = (a.top, a.bottom);
        let cols = (a.left, a.right);
        let header = (self.header_rows > 0).then(|| (a.top, a.top + self.header_rows - 1));
        let total = (self.totals_rows > 0).then(|| (a.bottom + 1 - self.totals_rows, a.bottom));
        let body = self.body();
        // The span holding this row, if it is one of `span`'s.
        let at = |span: Option<Span>| span.filter(|s| (s.0..=s.1).contains(&row));
        let (first, last) = (
            self.shown.first_column && col == a.left,
            self.shown.last_column && col == a.right,
        );
        // A corner cell: this column within the header or totals.
        let corner =
            |span: Option<Span>, shown: bool| at(span).filter(|_| shown).map(|s| (s, (col, col)));
        let mut merged = Dxf::default();
        for (part, format) in &self.style.parts {
            let range = match part {
                Part::WholeTable => Some((rows, cols)),
                Part::FirstRowStripe | Part::SecondRowStripe if self.shown.row_stripes => at(body)
                    .and_then(|(start, end)| {
                        let (band, second) = stripe(start, row, self.style.row_stripes, end);
                        (second == (*part == Part::SecondRowStripe)).then_some((band, cols))
                    }),
                Part::FirstColumnStripe | Part::SecondColumnStripe if self.shown.column_stripes => {
                    at(body).and_then(|body| {
                        let (band, second) = stripe(a.left, col, self.style.col_stripes, a.right);
                        (second == (*part == Part::SecondColumnStripe)).then_some((body, band))
                    })
                }
                Part::FirstColumn if first => Some((rows, (col, col))),
                Part::LastColumn if last => Some((rows, (col, col))),
                Part::HeaderRow => at(header).map(|h| (h, cols)),
                Part::TotalRow => at(total).map(|t| (t, cols)),
                Part::FirstHeaderCell => corner(header, first),
                Part::LastHeaderCell => corner(header, last),
                Part::FirstTotalCell => corner(total, first),
                Part::LastTotalCell => corner(total, last),
                _ => None,
            };
            if let Some((rows, cols)) = range {
                merged.or(&cell_edges(format, rows, cols, row, col));
            }
        }
        Some(merged)
    }
}

/// The stripe holding `at` in a run from `start` to `end` striped
/// `(first, second)` wide: its span, and whether it is a second stripe.
fn stripe(start: u32, at: u32, (first, second): (u32, u32), end: u32) -> (Span, bool) {
    let offset = (at - start) % (first + second);
    let is_second = offset >= first;
    let from = at - if is_second { offset - first } else { offset };
    let width = if is_second { second } else { first };
    ((from, (from + width - 1).min(end)), is_second)
}

/// `format` as it falls on cell `(row, col)` of the range `rows` × `cols`:
/// its outer edges where the cell is on them, its inner ones elsewhere.
fn cell_edges(format: &Dxf, rows: Span, cols: Span, row: u32, col: u32) -> Dxf {
    let b = format.border;
    let pick = |outer: bool, edge: Option<Edge>, inner: Option<Edge>| {
        if outer { edge } else { inner }
    };
    let mut out = format.clone();
    out.border.left = pick(col == cols.0, b.left, b.vertical);
    out.border.right = pick(col == cols.1, b.right, b.vertical);
    out.border.top = pick(row == rows.0, b.top, b.horizontal);
    out.border.bottom = pick(row == rows.1, b.bottom, b.horizontal);
    out.border.horizontal = None;
    out.border.vertical = None;
    out
}

/// `format` with a table style's `table` format under it: what the cell
/// sets itself, other than as the Normal style does, wins.
pub fn under(format: &Format, normal: &Format, table: &Dxf) -> Format {
    let mut out = format.clone();
    let (font, base) = (&mut out.font, &normal.font);
    if font.bold == base.bold {
        font.bold = table.bold.unwrap_or(font.bold);
    }
    if font.italic == base.italic {
        font.italic = table.italic.unwrap_or(font.italic);
    }
    if font.strike == base.strike {
        font.strike = table.strike.unwrap_or(font.strike);
    }
    if font.underline == base.underline {
        font.underline = table.underline.unwrap_or(font.underline);
    }
    if font.colour == base.colour {
        font.colour = table.colour.or(font.colour);
    }
    if out.fill == normal.fill {
        out.fill = table.fill.or(out.fill);
    }
    if out.number == normal.number
        && let Some(number) = &table.number
    {
        out.number.clone_from(number);
    }
    let t = table.border;
    for (edge, from) in [
        (&mut out.border.left, t.left),
        (&mut out.border.right, t.right),
        (&mut out.border.top, t.top),
        (&mut out.border.bottom, t.bottom),
    ] {
        if edge.width == 0.0
            && let Some(from) = from
        {
            *edge = from;
        }
    }
    out
}

#[cfg(test)]
#[path = "tables_tests.rs"]
mod tests;
