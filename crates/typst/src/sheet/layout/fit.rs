//! Rows to fit to their text before layout (see `sheet::fit`), and the
//! checks of whether a row's text may need more than its stored height.

use std::collections::BTreeSet;

use super::{Gen, INDENT, PAD_X, PAD_Y, row_height};
use crate::fonts::FontSet;
use crate::markup::pt;
use crate::sheet::area::print_blocks;
use crate::sheet::conditional;
use crate::sheet::formula::Value;
use crate::sheet::style::Horizontal;
use crate::sheet::{Cell, Sheet, Workbook};

/// Rows to fit to their text, as Excel does when it opens a workbook: rows
/// it did not size by hand whose text may need more than their height.
pub struct FitRows {
    /// Each row's page of the measuring document, in order: its cells that
    /// may grow side by side, each at its column's width, on a page as tall
    /// as the tallest (see `sheet::fit`).
    pub pages: Vec<String>,
    /// The row each page measures.
    pub rows: Vec<FitRow>,
}

/// A row to fit to its text.
pub struct FitRow {
    /// Its sheet's index.
    pub sheet: usize,
    pub row: u32,
    /// The scale its sheet prints at, which the page was measured at.
    pub scale: f64,
}

/// The rows of a workbook to fit and how to measure them. A row is measured
/// across every column its sheet prints; merged cells are left out, as
/// Excel's AutoFit leaves them out.
pub fn rows_to_fit(book: &Workbook, fonts: &FontSet) -> FitRows {
    let mut g = Gen::new(book, fonts, false);
    let mut fit = FitRows {
        pages: Vec::new(),
        rows: Vec::new(),
    };
    for (index, sheet) in book.sheets.iter().enumerate() {
        let blocks = print_blocks(book, sheet);
        if blocks.is_empty() {
            continue;
        }
        let scale = g.sheet_scale(sheet, &blocks);
        let (cols, rows) = if let [(cols, rows)] = blocks.as_slice() {
            (cols.clone(), rows.clone())
        } else {
            // Several print areas: every column and row any of them prints.
            let cols: BTreeSet<u32> = blocks.iter().flat_map(|(c, _)| c.iter().copied()).collect();
            let rows: BTreeSet<u32> = blocks.iter().flat_map(|(_, r)| r.iter().copied()).collect();
            (cols.into_iter().collect(), rows.into_iter().collect())
        };
        for row in rows {
            if sheet.row(row).custom || !g.row_may_grow(sheet, &cols, row) {
                continue;
            }
            let boxes = g.fit_boxes(index, sheet, &cols, row, scale);
            fit.pages
                .push(format!("#stack(dir: ltr, {})\n", boxes.join(", ")));
            fit.rows.push(FitRow {
                sheet: index,
                row,
                scale,
            });
        }
    }
    fit
}

impl Gen<'_> {
    /// A row's cells that may make it grow, outside merged ranges, each as
    /// a box of its text at its column's width with the cell's padding: as
    /// tall as the text makes the cell in the table.
    fn fit_boxes(
        &mut self,
        index: usize,
        sheet: &Sheet,
        cols: &[u32],
        row: u32,
        s: f64,
    ) -> Vec<String> {
        let mut boxes = Vec::new();
        for &col in cols {
            let Some(cell) = sheet.cells.get(&(row, col)) else {
                continue;
            };
            let room = row_height(sheet, row) - 2.0 * PAD_Y;
            if !self.cell_may_grow(cell, room) || sheet.merges.iter().any(|m| m.contains(row, col))
            {
                continue;
            }
            let format = self
                .book
                .cell_format(index, cell.style, row, col)
                .into_owned();
            let dxf = conditional::formats(self.book, &mut self.evaluator, index, row, col)
                .ok()
                .flatten();
            let Some(text) = self.text(cell, &format, dxf.as_ref()) else {
                continue;
            };
            let indent = f64::from(format.indent) * INDENT * s;
            let avail = (sheet.col(col).width * s - 2.0 * PAD_X * s - indent).max(0.0);
            let mut body = self.runs(&text.runs, text.colour, s, !format.wrap);
            if format.horizontal == Horizontal::Justify {
                body = format!("#par(justify: true)[{body}]");
            }
            boxes.push(format!(
                "box(width: {}, inset: (y: {}))[{body}]",
                pt(avail),
                pt(PAD_Y * s)
            ));
        }
        boxes
    }

    /// Whether a row's text may need more than its stored height.
    /// `cols` in order; only the row's own cells are looked at, as a wide
    /// sheet has far more columns than cells in a row.
    pub(super) fn row_may_grow(&mut self, sheet: &Sheet, cols: &[u32], row: u32) -> bool {
        let (Some(&first), Some(&last)) = (cols.first(), cols.last()) else {
            return false;
        };
        let room = row_height(sheet, row) - 2.0 * PAD_Y;
        sheet
            .cells
            .range((row, first)..=(row, last))
            .any(|(&(_, col), cell)| {
                cols.binary_search(&col).is_ok() && self.cell_may_grow(cell, room)
            })
    }

    /// Whether a cell's text may need more than `room` (its row's stored
    /// height less padding, points): wrapped or rotated text, or a font
    /// taller than that.
    fn cell_may_grow(&mut self, cell: &Cell, room: f64) -> bool {
        if matches!(&cell.value, Value::Empty) || cell.value == Value::Text(String::new()) {
            return false;
        }
        let format = self.book.styles.format(cell.style);
        if format.wrap || format.rotation != 0 {
            return true;
        }
        let run_sizes = cell.runs.iter().flatten().filter_map(|run| {
            run.props
                .as_ref()?
                .child("sz")?
                .attr("val")?
                .parse::<f64>()
                .ok()
        });
        let size = run_sizes.fold(format.font.size, f64::max);
        self.line_height(format.font.name.as_deref()) * size > room + 0.01
    }

    /// Height of one line of text of a font, in em, as Typst sets it
    /// (ascender to descender).
    fn line_height(&mut self, name: Option<&str>) -> f64 {
        if let Some(line) = self.line_heights.get(name.unwrap_or_default()) {
            return *line;
        }
        let (family, _) = self.fonts.resolve(name);
        let metrics = self.fonts.line_metrics(&family);
        let line = metrics.ascent + metrics.descent;
        self.line_heights
            .insert(name.unwrap_or_default().to_string(), line);
        line
    }
}
