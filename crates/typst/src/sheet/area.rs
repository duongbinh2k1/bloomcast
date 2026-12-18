//! What a sheet prints: its print areas, or the range its cells, merged
//! ranges and charts cover, less hidden rows and columns.

use super::formula::Value;
use super::{Area, Sheet, Workbook, drawing};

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
        let format = book.styles.format(cell.style);
        let border = format.border;
        let visible = !matches!(cell.value, Value::Empty)
            || format.fill.is_some()
            || [border.left, border.right, border.top, border.bottom]
                .iter()
                .any(|e| e.width > 0.0);
        if visible {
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
    // Charts print with the cells under them.
    for chart in &sheet.charts {
        let (bottom, right) = drawing::chart_end(sheet, chart);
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
