//! A block of rows written as one Typst table: column widths, row heights,
//! merged ranges as spans, title rows as a repeated header.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use super::cell::Slot;
use super::headings::HeadingCells;
use super::{Block, Gen, row_height};
use crate::drawingml::Rgb;
use crate::markup::{pt, rgb};
use crate::sheet::Area;

/// Merged ranges cut to a table: the table position (x, y) of a range's
/// first cell → its column span, row span and the range.
pub(super) type Spans = HashMap<(usize, usize), (usize, usize, Area)>;

/// Merged ranges cut to a table, and the positions their spans cover
/// besides their first cell.
struct Merges {
    spans: Spans,
    covered: BTreeSet<(usize, usize)>,
}

impl Gen<'_> {
    pub(super) fn table(&mut self, block: &Block<'_>) {
        let s = block.scale;
        let row_numbers = block.headings.map(|h| pt(h.width * s));
        let widths: Vec<String> = row_numbers
            .into_iter()
            .chain(block.cols.iter().map(|c| pt(block.sheet.col(*c).width * s)))
            .collect();
        let auto_rows = self.auto_rows(block);
        let letters = block.headings.filter(|_| block.letters);
        let heights: Vec<String> = letters
            .map(|h| pt(h.height * s))
            .into_iter()
            .chain(row_heights(block, &auto_rows))
            .collect();
        let stroke = if block.sheet.page.grid_lines {
            format!("{} + {}", pt(0.25 * s), rgb(Rgb::BLACK))
        } else {
            "none".to_string()
        };
        let merges = self.merges(block);
        self.drawing_overlays(block, &merges.spans);
        let headings = self.heading_cells(block);
        let (header_cells, body_cells) =
            self.table_cells(block, &merges, &auto_rows, headings.as_ref());
        let _ = writeln!(
            self.out,
            "#table(columns: ({}), rows: ({}), inset: 0pt, stroke: {stroke}, align: left + bottom,",
            join_lengths(&widths),
            join_lengths(&heights),
        );
        if !header_cells.is_empty() {
            let _ = writeln!(self.out, "table.header(repeat: true,\n{header_cells}),");
        }
        self.out.push_str(&body_cells);
        self.out.push_str(")\n");
    }

    /// Which of the table's rows grow to fit their text. A row Excel did
    /// not size by hand grows to fit its text; one whose text all fits on a
    /// line keeps its stored height, which saves Typst measuring it (a
    /// third of the layout time of a long sheet).
    fn auto_rows(&mut self, block: &Block<'_>) -> Vec<bool> {
        let sheet = block.sheet;
        block
            .all_rows
            .iter()
            .map(|r| {
                !block.fixed && !sheet.row(*r).custom && self.row_may_grow(sheet, &block.cols, *r)
            })
            .collect()
    }

    /// The sheet's merged ranges cut to the table's columns and rows.
    fn merges(&mut self, block: &Block<'_>) -> Merges {
        let x_of: HashMap<u32, usize> = block
            .cols
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i))
            .collect();
        let y_of: HashMap<u32, usize> = block
            .all_rows
            .iter()
            .enumerate()
            .map(|(i, r)| (*r, i))
            .collect();
        let header_len = block.header.len();
        let mut merges = Merges {
            spans: HashMap::new(),
            covered: BTreeSet::new(),
        };
        for merge in &block.sheet.merges {
            let xs: Vec<usize> = (merge.left..=merge.right)
                .filter_map(|c| x_of.get(&c).copied())
                .collect();
            let ys: Vec<usize> = (merge.top..=merge.bottom)
                .filter_map(|r| y_of.get(&r).copied())
                .collect();
            let (Some(&x0), Some(&y0)) = (xs.first(), ys.first()) else {
                continue;
            };
            // A span may not cross from the title rows into the body.
            let ys: Vec<usize> = ys
                .into_iter()
                .take_while(|y| (*y < header_len) == (y0 < header_len))
                .collect();
            let printed = (merge.top..=merge.bottom)
                .filter(|r| y_of.contains_key(r))
                .count();
            if ys.len() < printed {
                self.approximations.insert("split-merges");
            }
            for &y in &ys {
                for &x in &xs {
                    merges.covered.insert((x, y));
                }
            }
            merges.covered.remove(&(x0, y0));
            merges.spans.insert((x0, y0), (xs.len(), ys.len(), *merge));
        }
        merges
    }

    /// The table's cells, row by row: those of the title rows (under the
    /// column letters), then the body's, each row after its number. The
    /// first cell of a row that grows holds a strut keeping it at least as
    /// tall as stored.
    fn table_cells(
        &mut self,
        block: &Block<'_>,
        merges: &Merges,
        auto_rows: &[bool],
        headings: Option<&HeadingCells>,
    ) -> (String, String) {
        let mut header_cells = headings
            .filter(|_| block.letters)
            .map(|h| h.letters(&block.cols))
            .unwrap_or_default();
        let mut body_cells = String::new();
        for (y, &row) in block.all_rows.iter().enumerate() {
            let target = if y < block.header.len() {
                &mut header_cells
            } else {
                &mut body_cells
            };
            if let Some(headings) = headings {
                target.push_str(&headings.number(y, row));
            }
            let mut strut_done = !auto_rows[y];
            for (x, &col) in block.cols.iter().enumerate() {
                if merges.covered.contains(&(x, y)) {
                    continue;
                }
                let single = Area {
                    top: row,
                    left: col,
                    bottom: row,
                    right: col,
                };
                let (colspan, rowspan, area) =
                    merges.spans.get(&(x, y)).copied().unwrap_or((1, 1, single));
                let strut = if strut_done || rowspan > 1 {
                    None
                } else {
                    strut_done = true;
                    Some(row_height(block.sheet, row) * block.scale)
                };
                let slot = Slot {
                    x,
                    y,
                    colspan,
                    rowspan,
                    area,
                    strut,
                };
                if let Some(cell) = self.cell(block, &slot) {
                    let target = if y < block.header.len() {
                        &mut header_cells
                    } else {
                        &mut body_cells
                    };
                    target.push_str(&cell);
                    target.push_str(",\n");
                }
            }
        }
        (header_cells, body_cells)
    }
}

/// Each row's height: `auto` for a row that grows, else as stored.
fn row_heights(block: &Block<'_>, auto_rows: &[bool]) -> Vec<String> {
    block
        .all_rows
        .iter()
        .zip(auto_rows)
        .map(|(r, auto)| {
            if *auto {
                "auto".to_string()
            } else {
                pt(row_height(block.sheet, *r) * block.scale)
            }
        })
        .collect()
}

/// Lengths as a Typst array: one length needs a trailing comma.
fn join_lengths(items: &[String]) -> String {
    if items.len() == 1 {
        format!("{},", items[0])
    } else {
        items.join(", ")
    }
}
