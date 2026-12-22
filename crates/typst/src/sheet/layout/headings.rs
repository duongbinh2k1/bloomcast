//! Row and column headings, printed around a sheet's cells when it asks
//! (Page Layout → Print headings): column letters above every page and
//! row numbers to their left, in the Normal style's font, centred and
//! framed as Excel prints them.

use super::{Block, Gen};
use crate::drawingml::Rgb;
use crate::markup::{family, pt, rgb};
use crate::sheet::formula::column_letters;
use crate::sheet::{Sheet, Workbook};

/// Pixels around the row numbers, as around a column's digits.
const PAD_PX: f64 = 5.0;

/// The space headings take, in points at 100%.
#[derive(Debug, Clone, Copy)]
pub(super) struct Headings {
    /// Width of the row numbers' column.
    pub width: f64,
    /// Height of the column letters' row.
    pub height: f64,
}

/// The headings a sheet prints, its row numbers as wide as the last row
/// its blocks print needs; `None` when it prints none.
pub(super) fn headings(
    book: &Workbook,
    sheet: &Sheet,
    blocks: &[(Vec<u32>, Vec<u32>)],
) -> Option<Headings> {
    if !sheet.page.headings {
        return None;
    }
    let last = blocks.iter().filter_map(|(_, rows)| rows.last()).max();
    let digits = last.map_or(1, |r| (r + 1).to_string().len());
    let px = (digits as f64 * book.digit_width + PAD_PX).trunc();
    Some(Headings {
        width: px * 0.75,
        height: sheet.default_row,
    })
}

/// A table's heading cells, their look worked out once.
pub(super) struct HeadingCells {
    /// What every heading cell sets: its alignment and frame.
    look: String,
    /// The text style of its number or letters.
    text: String,
    /// Column letters head the table, moving rows down one.
    letters: bool,
}

impl Gen<'_> {
    /// The heading cells of a table, when it prints headings.
    pub(super) fn heading_cells(&mut self, block: &Block<'_>) -> Option<HeadingCells> {
        block.headings?;
        let font = self.book.styles.default_font().clone();
        let name = family(&self.family(font.name.as_deref()));
        let s = block.scale;
        Some(HeadingCells {
            look: format!(
                "align: center + horizon, stroke: {} + {}",
                pt(0.5 * s),
                rgb(Rgb::BLACK)
            ),
            text: format!("text(font: {name}, size: {})", pt(font.size * s)),
            letters: block.letters,
        })
    }
}

impl HeadingCells {
    /// The row of column letters, its corner first: the table's first row.
    pub(super) fn letters(&self, cols: &[u32]) -> String {
        let mut out = self.cell(0, 0, "");
        for (x, &col) in cols.iter().enumerate() {
            out.push_str(&self.cell(x + 1, 0, &column_letters(col)));
        }
        out
    }

    /// The number of `row`, at table position `y`, in the first column.
    pub(super) fn number(&self, y: usize, row: u32) -> String {
        let y = y + usize::from(self.letters);
        self.cell(0, y, &(row + 1).to_string())
    }

    fn cell(&self, x: usize, y: usize, text: &str) -> String {
        format!(
            "table.cell(x: {x}, y: {y}, {})[#{}[{text}]],\n",
            self.look, self.text
        )
    }
}

/// How far a cell's table position moves for the headings before it.
pub(super) fn offset(block: &Block<'_>) -> (usize, usize) {
    (
        usize::from(block.headings.is_some()),
        usize::from(block.letters),
    )
}
