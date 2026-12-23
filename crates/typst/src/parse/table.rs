//! Tables: grid, borders, indent, cell merges and shading.

use super::{Reader, frames};
use crate::model::{Align, Block, Cell, CellAlign, Margins, Row, Table};
use crate::styles::{cell_borders, margin_sides, table_borders, toggle, twips};
use crate::xml::Element;

/// Word's widest table: 63 grid columns. A larger span or offset is only a
/// hostile file, and would size the merge bookkeeping.
const MAX_GRID_COLUMNS: usize = 63;

impl Reader<'_> {
    /// A `w:tbl`: in the text, or in the frame its `w:tblpPr` floats it in.
    pub(super) fn table_block(&mut self, tbl: &Element) -> Block {
        let table = self.table(tbl);
        match tbl.child("tblPr").and_then(|p| p.child("tblpPr")) {
            Some(position) => frames::floating_table(position, table),
            None => Block::Table(table),
        }
    }

    fn table(&mut self, tbl: &Element) -> Table {
        let tblpr = tbl.child("tblPr");
        let columns: Vec<f64> = tbl
            .child("tblGrid")
            .map(|grid| {
                grid.elements()
                    .filter(|c| c.name == "gridCol")
                    .map(|c| c.attr("w").and_then(twips).unwrap_or(0.0))
                    .collect()
            })
            .unwrap_or_default();
        let direct_borders = tblpr.and_then(|p| p.child("tblBorders"));
        let borders = match direct_borders {
            Some(b) => table_borders(b),
            None => self
                .sheet
                .table_borders(tblpr.and_then(|p| p.child_val("tblStyle"))),
        };
        let style_margins = self
            .sheet
            .table_cell_margins(tblpr.and_then(|p| p.child_val("tblStyle")));
        let direct_margins = tblpr
            .and_then(|p| p.child("tblCellMar"))
            .map(margin_sides)
            .unwrap_or_default();
        let cell_margins = Margins::WORD.with(style_margins.overlay(direct_margins));
        let align = match tblpr.and_then(|p| p.child_val("jc")) {
            Some("center") => Align::Center,
            Some("right" | "end") => Align::Right,
            _ => Align::Left,
        };
        // Word 2013+ measures the indent to the table's edge; only fixed
        // widths are understood (a percentage indent is rare).
        let indent = tblpr
            .and_then(|p| p.child("tblInd"))
            .filter(|i| i.attr("type").is_none_or(|t| t == "dxa"))
            .and_then(|i| i.attr("w"))
            .and_then(twips)
            .unwrap_or(0.0);

        // (row, grid column) of each cell that starts a vertical merge.
        let mut rows: Vec<Row> = Vec::new();
        let mut header_rows = 0;
        let mut counting_headers = true;
        // By grid column: the cell a vertical merge started from there.
        let mut merge_origin: Vec<Option<MergeOrigin>> = vec![None; columns.len().max(1)];
        for tr in tbl.elements().filter(|e| e.name == "tr") {
            let trpr = tr.child("trPr");
            if counting_headers && trpr.and_then(|p| p.child("tblHeader")).is_some_and(toggle) {
                header_rows += 1;
            } else {
                counting_headers = false;
            }
            let min_height = trpr
                .and_then(|p| p.child("trHeight"))
                .and_then(|h| h.attr("val"))
                .and_then(twips);
            let cant_split = trpr.and_then(|p| p.child("cantSplit")).is_some_and(toggle);
            let row_index = rows.len();
            let mut cells = Vec::new();
            // Grid columns left empty before the row's first cell.
            let mut grid = trpr
                .and_then(|p| p.child_val("gridBefore"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(MAX_GRID_COLUMNS);
            for tc in cells_of(tr) {
                let tcpr = tc.child("tcPr");
                let span = tcpr
                    .and_then(|p| p.child_val("gridSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, MAX_GRID_COLUMNS);
                if grid >= merge_origin.len() {
                    merge_origin.resize(grid + span, None);
                }
                let merge = tcpr.and_then(|p| p.child("vMerge"));
                let continues = merge
                    .is_some_and(|v| v.attr("val") != Some("restart"))
                    .then(|| merge_origin[grid].as_mut())
                    .flatten()
                    // Word merges a cell into the one right above it, of
                    // the same width; any other stays a cell of its own.
                    .filter(|o| o.span == span && o.last_row + 1 == row_index);
                if let Some(origin) = continues {
                    origin.last_row = row_index;
                    if let Some(cell) = rows
                        .get_mut(origin.row)
                        .and_then(|row| row.cells.get_mut(origin.cell))
                    {
                        cell.row_span += 1;
                    }
                    grid += span;
                    continue;
                }
                merge_origin[grid] = merge.map(|_| MergeOrigin {
                    row: row_index,
                    cell: cells.len(),
                    span,
                    last_row: row_index,
                });
                let mut blocks = Vec::new();
                for child in tc.elements() {
                    self.block(child, &mut blocks);
                }
                cells.push(Cell {
                    column: grid,
                    col_span: span,
                    row_span: 1,
                    fill: tcpr
                        .and_then(|p| p.child("shd"))
                        .and_then(|s| s.attr("fill"))
                        .filter(|f| f.len() == 6 && f.chars().all(|c| c.is_ascii_hexdigit()))
                        .map(str::to_ascii_uppercase),
                    valign: match tcpr.and_then(|p| p.child_val("vAlign")) {
                        Some("center") => CellAlign::Center,
                        Some("bottom") => CellAlign::Bottom,
                        _ => CellAlign::Top,
                    },
                    borders: tcpr
                        .and_then(|p| p.child("tcBorders"))
                        .map(cell_borders)
                        .unwrap_or_default(),
                    margins: cell_margins.with(
                        tcpr.and_then(|p| p.child("tcMar"))
                            .map(margin_sides)
                            .unwrap_or_default(),
                    ),
                    blocks,
                });
                grid += span;
            }
            rows.push(Row {
                cells,
                min_height,
                cant_split,
            });
        }
        Table {
            columns,
            rows,
            header_rows,
            indent,
            borders,
            cell_margins,
            align,
        }
    }
}

/// Where a vertical merge (`w:vMerge`) started, and the last row it
/// reaches so far.
#[derive(Debug, Clone, Copy)]
struct MergeOrigin {
    /// The row and the index among its cells of the merged cell.
    row: usize,
    cell: usize,
    span: usize,
    last_row: usize,
}

/// `w:tc` of a row, looking through content controls around cells.
fn cells_of(tr: &Element) -> Vec<&Element> {
    let mut cells = Vec::new();
    for child in tr.elements() {
        match child.name.as_str() {
            "tc" => cells.push(child),
            "sdt" => {
                if let Some(content) = child.child("sdtContent") {
                    cells.extend(content.elements().filter(|e| e.name == "tc"));
                }
            }
            _ => {}
        }
    }
    cells
}
