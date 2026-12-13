//! Tables: grid, borders, indent, cell merges and shading.

use super::Reader;
use crate::model::{Align, Cell, CellAlign, Margins, Row, Table};
use crate::styles::{cell_borders, margin_sides, table_borders, toggle, twips};
use crate::xml::Element;

impl Reader<'_> {
    pub(super) fn table(&mut self, tbl: &Element) -> Table {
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
        if tblpr.and_then(|p| p.child("tblpPr")).is_some() {
            self.unsupported.insert("floating-tables");
        }

        // (row, grid column) of each cell that starts a vertical merge.
        let mut rows: Vec<Row> = Vec::new();
        let mut header_rows = 0;
        let mut counting_headers = true;
        let mut merge_origin: Vec<Option<(usize, usize)>> = vec![None; columns.len().max(1)];
        for tr in tbl.elements().filter(|e| e.name == "tr") {
            let trpr = tr.child("trPr");
            if counting_headers && trpr.and_then(|p| p.child("tblHeader")).is_some_and(toggle) {
                header_rows += 1;
            } else {
                counting_headers = false;
            }
            if trpr.and_then(|p| p.child("gridBefore")).is_some() {
                self.unsupported.insert("uneven-rows");
            }
            let min_height = trpr
                .and_then(|p| p.child("trHeight"))
                .and_then(|h| h.attr("val"))
                .and_then(twips);
            let cant_split = trpr.and_then(|p| p.child("cantSplit")).is_some_and(toggle);
            let row_index = rows.len();
            let mut cells = Vec::new();
            let mut grid = 0;
            for tc in cells_of(tr) {
                let tcpr = tc.child("tcPr");
                let span = tcpr
                    .and_then(|p| p.child_val("gridSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                if grid >= merge_origin.len() {
                    merge_origin.resize(grid + span, None);
                }
                match tcpr.and_then(|p| p.child("vMerge")) {
                    Some(v) if v.attr("val") != Some("restart") => {
                        // Continuation: extend the origin's row span, emit nothing.
                        if let Some((r, c)) = merge_origin[grid]
                            && let Some(origin) =
                                rows.get_mut(r).and_then(|row| row.cells.get_mut(c))
                        {
                            origin.row_span += 1;
                        }
                        grid += span;
                        continue;
                    }
                    Some(_) => merge_origin[grid] = Some((row_index, cells.len())),
                    None => merge_origin[grid] = None,
                }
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
