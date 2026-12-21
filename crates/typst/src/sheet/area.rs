//! What a sheet prints: its print areas, or the range its cells, merged
//! ranges, tables and charts cover, less hidden rows and columns.

use super::formula::Value;
use super::{Area, Cell, Sheet, Workbook, drawing};

/// Cells a workbook prints, on every page.
pub fn printed_cells(book: &Workbook) -> usize {
    book.sheets
        .iter()
        .flat_map(|sheet| print_blocks(book, sheet))
        .map(|(cols, rows)| cols.len() * rows.len())
        .sum()
}

/// The visible columns and rows of each area a sheet prints; none for a
/// hidden sheet.
pub(super) fn print_blocks(book: &Workbook, sheet: &Sheet) -> Vec<(Vec<u32>, Vec<u32>)> {
    if !sheet.visible {
        return Vec::new();
    }
    let areas = if sheet.print_areas.is_empty() {
        used_area(book, sheet).into_iter().collect()
    } else {
        sheet.print_areas.clone()
    };
    let mut blocks = Vec::new();
    for area in &areas {
        let cols: Vec<u32> = (area.left..=area.right)
            .filter(|c| !sheet.col(*c).hidden)
            .collect();
        let rows: Vec<u32> = (area.top..=area.bottom)
            .filter(|r| !sheet.row(*r).hidden)
            .collect();
        if !cols.is_empty() && !rows.is_empty() {
            blocks.push((cols, rows));
        }
    }
    blocks
}

/// The cells a sheet prints without a print area: those with a value, a
/// fill or a border, and the merged ranges they start.
fn used_area(book: &Workbook, sheet: &Sheet) -> Option<Area> {
    let mut area: Option<Area> = None;
    for (&(row, col), cell) in &sheet.cells {
        if shows(book, cell) {
            grow(&mut area, row, col, row, col);
        }
    }
    if let Some(base) = area {
        for merge in &sheet.merges {
            if base.contains(merge.top, merge.left) {
                grow(&mut area, merge.top, merge.left, merge.bottom, merge.right);
            }
        }
    }
    // A table's style colours its empty cells too.
    for table in &sheet.tables {
        let t = table.area;
        grow(&mut area, t.top, t.left, t.bottom, t.right);
    }
    // Charts print with the cells under them.
    for chart in &sheet.drawings {
        let (bottom, right) = drawing::end_of(sheet, chart);
        grow(&mut area, chart.from.row, chart.from.col, bottom, right);
    }
    area
}

fn grow(area: &mut Option<Area>, top: u32, left: u32, bottom: u32, right: u32) {
    *area = Some(match *area {
        None => Area {
            top,
            left,
            bottom,
            right,
        },
        Some(a) => Area {
            top: a.top.min(top),
            left: a.left.min(left),
            bottom: a.bottom.max(bottom),
            right: a.right.max(right),
        },
    });
}

/// Whether a cell puts ink on the page: a value, a fill or a border.
fn shows(book: &Workbook, cell: &Cell) -> bool {
    let format = book.styles.format(cell.style);
    let border = format.border;
    !matches!(cell.value, Value::Empty)
        || format.fill.is_some()
        || [border.left, border.right, border.top, border.bottom]
            .iter()
            .any(|e| e.width > 0.0)
}

/// Whether a page of these columns and rows (both in order) prints
/// anything: a cell that shows, a merged range drawn from one, or a chart.
/// Excel leaves out a page that prints nothing.
pub(super) fn prints_something(book: &Workbook, sheet: &Sheet, cols: &[u32], rows: &[u32]) -> bool {
    let (Some(&left), Some(&right)) = (cols.first(), cols.last()) else {
        return false;
    };
    let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else {
        return false;
    };
    let page = Area {
        top,
        left,
        bottom,
        right,
    };
    let overlaps = |area: &Area| {
        area.top <= page.bottom
            && area.bottom >= page.top
            && area.left <= page.right
            && area.right >= page.left
    };
    let cell_shows = rows.iter().any(|&row| {
        sheet
            .cells
            .range((row, left)..=(row, right))
            .any(|(&(_, col), cell)| cols.binary_search(&col).is_ok() && shows(book, cell))
    });
    cell_shows
        || sheet.tables.iter().any(|t| overlaps(&t.area))
        || sheet.merges.iter().any(|m| {
            overlaps(m)
                && sheet
                    .cells
                    .get(&(m.top, m.left))
                    .is_some_and(|cell| shows(book, cell))
        })
        || sheet.drawings.iter().any(|chart| {
            let (bottom, right) = drawing::end_of(sheet, chart);
            overlaps(&Area {
                top: chart.from.row,
                left: chart.from.col,
                bottom,
                right,
            })
        })
}
