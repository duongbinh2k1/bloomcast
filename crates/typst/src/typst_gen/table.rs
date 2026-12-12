//! Tables: column grid, per-side cell borders, merges, shading, and
//! breaking words too wide for their cell.

use std::fmt::Write;

use super::{Generator, pt};
use crate::model::{Align, Cell, CellAlign, Table, TableBorders};

impl Generator<'_> {
    pub(super) fn table(&mut self, table: &Table) {
        let columns = if table.columns.iter().sum::<f64>() > 0.0 {
            let widths: Vec<String> = table.columns.iter().map(|w| pt(*w)).collect();
            format!("({},)", widths.join(", "))
        } else {
            table
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.col_span).sum::<usize>())
                .max()
                .unwrap_or(1)
                .to_string()
        };
        let align = match table.align {
            Align::Center => "center",
            Align::Right => "right",
            Align::Left | Align::Justify => "left",
        };
        let _ = writeln!(
            self.out,
            "#pad(left: {})[#align({align})[#table(columns: {columns}, stroke: none, inset: (x: {}, y: 0pt), align: left + top,",
            pt(if table.align == Align::Left {
                table.indent
            } else {
                0.0
            }),
            pt(table.cell_padding),
        );
        let grid_width = table.columns.len().max(
            table
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.col_span).sum::<usize>())
                .max()
                .unwrap_or(1),
        );
        for (index, row) in table.rows.iter().enumerate() {
            let header = index < table.header_rows;
            if header && index == 0 {
                self.out.push_str("table.header(repeat: true,\n");
            }
            for cell in &row.cells {
                let edges = Edges {
                    top: index == 0,
                    left: cell.column == 0,
                    bottom: index + cell.row_span >= table.rows.len(),
                    right: cell.column + cell.col_span >= grid_width,
                };
                let width: f64 = table
                    .columns
                    .iter()
                    .skip(cell.column)
                    .take(cell.col_span)
                    .sum::<f64>()
                    - 2.0 * table.cell_padding;
                let outer = self.cell_width.replace(width);
                self.cell(cell, cell_stroke(&table.borders, cell, edges));
                self.cell_width = outer;
            }
            if header && index + 1 == table.header_rows {
                self.out.push_str("),\n");
            }
        }
        self.out.push_str(")]]\n");
    }

    fn cell(&mut self, cell: &Cell, stroke: String) {
        let _ = write!(
            self.out,
            "table.cell(colspan: {}, rowspan: {}, align: left + {}",
            cell.col_span,
            cell.row_span,
            match cell.valign {
                CellAlign::Top => "top",
                CellAlign::Center => "horizon",
                CellAlign::Bottom => "bottom",
            }
        );
        if let Some(fill) = &cell.fill {
            let _ = write!(self.out, ", fill: rgb(\"#{fill}\")");
        }
        let _ = write!(self.out, ", stroke: {stroke}");
        self.out.push_str(")[\n");
        self.blocks(&cell.blocks, false);
        self.out.push_str("],\n");
    }
}

/// Word breaks a word that is wider than its line between any two
/// letters; Typst would let it overflow. Words too wide for the cell get a
/// zero-width space between letters (not before combining marks).
pub(super) fn breakable_words(text: &str, too_wide: impl Fn(&str) -> bool) -> String {
    if !text.split_whitespace().any(&too_wide) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() * 2);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if too_wide(word) {
            for (i, c) in word.chars().enumerate() {
                if i > 0 && !is_combining(c) {
                    out.push('\u{200B}');
                }
                out.push(c);
            }
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn is_combining(c: char) -> bool {
    matches!(u32::from(c), 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Which sides of a cell lie on the table's outer edge.
#[derive(Clone, Copy)]
struct Edges {
    top: bool,
    left: bool,
    bottom: bool,
    right: bool,
}

/// Word's border for each side of a cell: the cell's own `tcBorders` side
/// if it names one, else the table's outer line on an edge or its inside
/// line between cells.
fn cell_stroke(table: &TableBorders, cell: &Cell, edges: Edges) -> String {
    let side = |own: Option<bool>, edge: bool, outer: bool, inner: bool| {
        if own.unwrap_or(if edge { outer } else { inner }) {
            LINE
        } else {
            "none"
        }
    };
    let own = cell.borders;
    format!(
        "(top: {}, left: {}, bottom: {}, right: {})",
        side(own.top, edges.top, table.top, table.inside_h),
        side(own.left, edges.left, table.left, table.inside_v),
        side(own.bottom, edges.bottom, table.bottom, table.inside_h),
        side(own.right, edges.right, table.right, table.inside_v),
    )
}

/// A single Word border (`sz` 4 = half a point).
const LINE: &str = "0.5pt + black";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_wider_than_the_cell_become_breakable() {
        let wide = |w: &str| w.chars().count() > 5;
        assert_eq!(breakable_words("short words", wide), "short words");
        assert_eq!(
            breakable_words("a longwords b", wide),
            "a l\u{200B}o\u{200B}n\u{200B}g\u{200B}w\u{200B}o\u{200B}r\u{200B}d\u{200B}s b"
        );
        assert_eq!(
            breakable_words("e\u{301}e\u{301}e\u{301}", |_| true),
            "e\u{301}\u{200B}e\u{301}\u{200B}e\u{301}"
        );
    }
}
