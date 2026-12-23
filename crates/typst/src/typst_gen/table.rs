//! Tables: column grid, per-side cell borders, merges, shading, and
//! breaking words too wide for their cell.

use std::fmt::Write;

use super::Generator;
use crate::markup::{pt, rgb_hex};
use crate::model::{Align, Cell, CellAlign, Margins, Table, TableBorders};

impl Generator<'_> {
    /// Where the table starts and how what is left is aligned. With a known
    /// grid the offset is computed: Word aligns a table wider than its
    /// column by its right edge (or centre), running past the left margin,
    /// where Typst's `align` would keep it at the left.
    fn table_offset(&self, table: &Table) -> (f64, &'static str) {
        let total: f64 = table.columns.iter().sum();
        let available = self.cell_width.unwrap_or(self.column_width);
        match table.align {
            Align::Left | Align::Justify => (table.indent, "left"),
            _ if total <= 0.0 || available <= 0.0 => (
                0.0,
                if table.align == Align::Center {
                    "center"
                } else {
                    "right"
                },
            ),
            Align::Center => ((available - total) / 2.0, "left"),
            Align::Right => (available - total, "left"),
        }
    }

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
        let (offset, align) = self.table_offset(table);
        let _ = writeln!(
            self.out,
            "#pad(left: {})[#align({align})[#table(columns: {columns}, stroke: none, inset: {}, align: left + top,",
            pt(offset),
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
                let sides = cell_sides(&table.borders, cell, edges);
                // Word gives a row's border its own height above the text
                // (and the table's last border below it); Typst draws
                // strokes over the inset.
                let mut margins = cell.margins;
                if sides.top {
                    margins.top += BORDER;
                }
                if edges.bottom && sides.bottom {
                    margins.bottom += BORDER;
                }
                let own_inset = (margins != table.cell_margins).then_some(margins);
                // `w:trHeight` counts the cell margins; a cell spanning rows
                // is left to the rows it spans.
                let min_height = row
                    .min_height
                    .filter(|_| cell.row_span == 1)
                    .map(|h| h - margins.top - margins.bottom)
                    .filter(|h| *h > 0.0);
                let stroke = sides.stroke();
                self.cell(cell, index, stroke, own_inset, !row.cant_split, min_height);
                self.cell_width = outer;
            }
            if header && index + 1 == table.header_rows {
                self.out.push_str("),\n");
            }
        }
        self.out.push_str(")]]\n");
    }

    /// Cell `cell` of row `y`, placed at its grid column: a row whose
    /// cells stop short of the grid's end leaves its last columns empty.
    fn cell(
        &mut self,
        cell: &Cell,
        y: usize,
        stroke: String,
        own_inset: Option<Margins>,
        breakable: bool,
        min_height: Option<f64>,
    ) {
        let valign = match cell.valign {
            CellAlign::Top => "top",
            CellAlign::Center => "horizon",
            CellAlign::Bottom => "bottom",
        };
        let _ = write!(
            self.out,
            "table.cell(x: {}, y: {y}, colspan: {}, rowspan: {}, align: left + {valign}",
            cell.column, cell.col_span, cell.row_span,
        );
        if let Some(fill) = &cell.fill {
            let _ = write!(self.out, ", fill: {}", rgb_hex(fill));
        }
        if !breakable {
            self.out.push_str(", breakable: false");
        }
        let _ = write!(self.out, ", stroke: {stroke}");
        if let Some(margins) = own_inset {
            let _ = write!(self.out, ", inset: {}", inset(margins));
        }
        self.out.push_str(")[\n");
        // Typst rows have no minimum height: an empty column as tall as
        // the minimum holds the row open, the text aligned beside it.
        if let Some(height) = min_height {
            let _ = writeln!(
                self.out,
                "#grid(columns: (0pt, 1fr), align: left + {valign}, box(height: {}), [",
                pt(height)
            );
        }
        self.blocks(&cell.blocks, false);
        if min_height.is_some() {
            self.out.push_str("])\n");
        }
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
/// it at the line's edge (after a slash or hyphen when one fits, else
/// between letters); Typst would let it overflow. The breaks are computed
/// here from the font's advances (`fits` says whether a piece fits on one
/// line) and written as mandatory breaks (U+2028), which leave no
/// character in the PDF's text, unlike zero-width spaces.
pub(super) fn breakable_words(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if text.split_whitespace().all(&fits) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut word = String::new();
    let mut space = String::new();
    let flush = |word: &mut String, space: &mut String, out: &mut String| {
        let wide = !word.is_empty() && !fits(word);
        if wide && !out.is_empty() && !space.is_empty() {
            out.push(LINE_SEPARATOR);
        } else {
            out.push_str(space);
        }
        space.clear();
        if wide {
            out.push_str(&word_lines(word, &fits).join(&LINE_SEPARATOR.to_string()));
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

/// A too-wide word cut into lines, each as full as fits; the last one
/// stays open for the text after it.
fn word_lines(word: &str, fits: &impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for piece in word.split_inclusive(['/', '-']) {
        if fits(&format!("{line}{piece}")) {
            line.push_str(piece);
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        if fits(piece) {
            line.push_str(piece);
            continue;
        }
        for cluster in clusters(piece) {
            if line.is_empty() || fits(&format!("{line}{cluster}")) {
                line.push_str(cluster);
            } else {
                lines.push(std::mem::replace(&mut line, cluster.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

/// Letters with the combining marks that follow them.
fn clusters(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut chars = rest.char_indices();
        chars.next()?;
        let end = chars
            .find(|(_, c)| !is_combining(*c))
            .map_or(rest.len(), |(i, _)| i);
        let (cluster, tail) = rest.split_at(end);
        rest = tail;
        Some(cluster)
    })
}

/// A mandatory line break inside a Typst string.
pub(super) const LINE_SEPARATOR: char = '\u{2028}';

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
fn cell_sides(table: &TableBorders, cell: &Cell, edges: Edges) -> Sides {
    let side = |own: Option<bool>, edge: bool, outer: bool, inner: bool| {
        own.unwrap_or(if edge { outer } else { inner })
    };
    let own = cell.borders;
    Sides {
        top: side(own.top, edges.top, table.top, table.inside_h),
        left: side(own.left, edges.left, table.left, table.inside_v),
        bottom: side(own.bottom, edges.bottom, table.bottom, table.inside_h),
        right: side(own.right, edges.right, table.right, table.inside_v),
    }
}

/// Which sides of a cell carry a border.
struct Sides {
    top: bool,
    left: bool,
    bottom: bool,
    right: bool,
}

impl Sides {
    /// The Typst `stroke` of the cell.
    fn stroke(&self) -> String {
        let line = |on: bool| if on { LINE } else { "none" };
        format!(
            "(top: {}, left: {}, bottom: {}, right: {})",
            line(self.top),
            line(self.left),
            line(self.bottom),
            line(self.right),
        )
    }
}

/// A single Word border (`sz` 4 = half a point).
const LINE: &str = "0.5pt + black";
/// Its width in points.
const BORDER: f64 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_wider_than_the_cell_get_their_own_lines() {
        let fits = |w: &str| w.chars().filter(|c| !is_combining(*c)).count() <= 5;
        assert_eq!(breakable_words("short words", fits), "short words");
        // Own line, then as many letters as fit per line.
        assert_eq!(
            breakable_words("a longwords b", fits),
            "a\u{2028}longw\u{2028}ords b"
        );
        // Combining marks stay with their letter.
        assert_eq!(
            breakable_words("e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}", fits),
            "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}\u{2028}e\u{301}"
        );
        // A leading space stays (nothing before it on the line).
        assert_eq!(breakable_words(" abcdefg", fits), " abcde\u{2028}fg");
        // Slashes and hyphens first; only pieces still too wide by letter.
        assert_eq!(breakable_words("ab/cde-f", fits), "ab/\u{2028}cde-f");
        assert_eq!(breakable_words("abcdefgh/i", fits), "abcde\u{2028}fgh/i");
    }
}
