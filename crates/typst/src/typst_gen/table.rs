//! Tables: column grid, per-side cell borders, merges, shading, and
//! breaking words too wide for their cell.

use std::fmt::Write;

use super::{Generator, pt};
use crate::model::{Align, Cell, CellAlign, Margins, Table, TableBorders};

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
            "#pad(left: {})[#align({align})[#table(columns: {columns}, stroke: none, inset: {}, align: left + top,",
            pt(if table.align == Align::Left {
                table.indent
            } else {
                0.0
            }),
            inset(table.cell_margins),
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
                    - cell.margins.left
                    - cell.margins.right;
                let outer = self.cell_width.replace(width);
                let own_inset = (cell.margins != table.cell_margins).then_some(cell.margins);
                self.cell(cell, cell_stroke(&table.borders, cell, edges), own_inset);
                self.cell_width = outer;
            }
            if header && index + 1 == table.header_rows {
                self.out.push_str("),\n");
            }
        }
        self.out.push_str(")]]\n");
    }

    fn cell(&mut self, cell: &Cell, stroke: String, own_inset: Option<Margins>) {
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
        if let Some(margins) = own_inset {
            let _ = write!(self.out, ", inset: {}", inset(margins));
        }
        self.out.push_str(")[\n");
        self.blocks(&cell.blocks, false);
        self.out.push_str("],\n");
    }
}

/// A Typst `inset` for cell margins.
fn inset(m: Margins) -> String {
    format!(
        "(top: {}, left: {}, bottom: {}, right: {})",
        pt(m.top),
        pt(m.left),
        pt(m.bottom),
        pt(m.right)
    )
}

/// Word moves a word wider than its line to a line of its own and breaks
/// it there between any two letters, at the line's edge; Typst would let it
/// overflow. A word too wide for the cell gets a forced break before it
/// (U+2028, a mandatory break, in place of the space); it then breaks after
/// a slash or hyphen inside it, and only the pieces still too wide get a
/// zero-width space between their letters (not before combining marks).
pub(super) fn breakable_words(text: &str, too_wide: impl Fn(&str) -> bool) -> String {
    if !text.split_whitespace().any(&too_wide) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() * 2);
    let mut word = String::new();
    let mut space = String::new();
    let flush = |word: &mut String, space: &mut String, out: &mut String| {
        let wide = !word.is_empty() && too_wide(word);
        if wide && !out.is_empty() && !space.is_empty() {
            out.push(LINE_SEPARATOR);
        } else {
            out.push_str(space);
        }
        space.clear();
        if wide {
            for (index, piece) in word.split_inclusive(['/', '-']).enumerate() {
                if index > 0 {
                    out.push('\u{200B}');
                }
                if too_wide(piece) {
                    for (i, c) in piece.chars().enumerate() {
                        if i > 0 && !is_combining(c) {
                            out.push('\u{200B}');
                        }
                        out.push(c);
                    }
                } else {
                    out.push_str(piece);
                }
            }
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() {
            if !word.is_empty() {
                flush(&mut word, &mut space, &mut out);
            }
            space.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut space, &mut out);
    out
}

/// A mandatory line break inside a Typst string.
const LINE_SEPARATOR: char = '\u{2028}';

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
            "a\u{2028}l\u{200B}o\u{200B}n\u{200B}g\u{200B}w\u{200B}o\u{200B}r\u{200B}d\u{200B}s b"
        );
        assert_eq!(
            breakable_words("e\u{301}e\u{301}e\u{301}", |_| true),
            "e\u{301}\u{200B}e\u{301}\u{200B}e\u{301}"
        );
        let wide = |w: &str| w.chars().count() > 2;
        // A leading space stays (nothing before it on the line); each wide
        // word after another starts its own line.
        assert_eq!(breakable_words(" abc", wide), " a\u{200B}b\u{200B}c");
        assert_eq!(
            breakable_words("abc  abc ok", wide),
            "a\u{200B}b\u{200B}c\u{2028}a\u{200B}b\u{200B}c ok"
        );
        // Slashes and hyphens first; only pieces still too wide by letter.
        let wide = |w: &str| w.chars().count() > 3;
        assert_eq!(breakable_words("ab/cd-e", wide), "ab/\u{200B}cd-\u{200B}e");
        assert_eq!(
            breakable_words("abcd/e", wide),
            "a\u{200B}b\u{200B}c\u{200B}d\u{200B}/\u{200B}e"
        );
    }
}
