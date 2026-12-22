//! A sheet cut into pages: columns into groups as wide as the page, rows
//! at manual breaks, and rows planned into pages ahead where their heights
//! are known.

use super::{Gen, row_height, title_rows};
use crate::markup::round_pt;
use crate::sheet::{Sheet, pages};

/// The pages of a run of rows between manual breaks, whether its rows all
/// keep their heights, and whether the pages were planned ahead.
type RowPages = (Vec<Vec<u32>>, bool, bool);

impl Gen<'_> {
    /// Rows cut into pages, `letters` (points) under the top of each for
    /// the column headings. Rows are as tall on every column group's
    /// pages, so each run of rows between manual breaks is cut into the
    /// same pages for all.
    pub(super) fn row_pages(
        &mut self,
        sheet: &Sheet,
        cols: &[u32],
        rows: &[u32],
        scale: f64,
        letters: f64,
    ) -> Vec<RowPages> {
        let page = sheet.page;
        // The page's body as Typst gets it, from the rounded page setup,
        // less the column letters' row heading every page.
        let body_h =
            round_pt(page.height) - round_pt(page.top) - round_pt(page.bottom) - round_pt(letters);
        row_chunks(sheet, rows)
            .iter()
            .map(|chunk| {
                let fixed = self.keeps_heights(sheet, cols, chunk);
                let (pages, planned) = self.plan_pages(sheet, chunk, scale, body_h, fixed);
                (pages, fixed, planned)
            })
            .collect()
    }

    /// Whether rows, and the sheet's title rows, all keep their stored
    /// heights in these columns (in order): sized by hand, or text that
    /// fits.
    fn keeps_heights(&mut self, sheet: &Sheet, cols: &[u32], rows: &[u32]) -> bool {
        let titles = title_rows(sheet);
        !rows
            .iter()
            .chain(&titles)
            .any(|r| !sheet.row(*r).custom && self.row_may_grow(sheet, cols, *r))
    }

    /// A table's rows cut into pages ahead (see `pages`), when they are
    /// `fixed` (see `keeps_heights`): then each page can be laid out on its
    /// own, and one that prints nothing left out; with `true`. Otherwise
    /// one table, which Typst breaks into pages, with `false`.
    fn plan_pages(
        &self,
        sheet: &Sheet,
        rows: &[u32],
        scale: f64,
        body_height: f64,
        fixed: bool,
    ) -> (Vec<Vec<u32>>, bool) {
        let whole = || (vec![rows.to_vec()], false);
        if !self.paginate || !fixed {
            return whole();
        }
        let titles = title_rows(sheet);
        // Heights as the markup writes them, so the sums match Typst's.
        let height = |row: u32| round_pt(row_height(sheet, row) * scale);
        match pages::plan(rows, &titles, height, body_height, &sheet.merges) {
            Some(pages) => (pages, true),
            None => whole(),
        }
    }
}

/// Columns split into pages: as many as fit the printable width, and a
/// new page at each manual column break.
pub(super) fn column_groups(sheet: &Sheet, cols: &[u32], scale: f64, avail: f64) -> Vec<Vec<u32>> {
    let mut groups: Vec<Vec<u32>> = Vec::new();
    let mut current: Vec<u32> = Vec::new();
    let mut width = 0.0;
    for &col in cols {
        let w = sheet.col(col).width * scale;
        let manual = sheet.col_breaks.contains(&col);
        if !current.is_empty() && (manual || width + w > avail + 0.01) {
            groups.push(std::mem::take(&mut current));
            width = 0.0;
        }
        current.push(col);
        width += w;
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// Rows split at manual page breaks (automatic ones are Typst's).
fn row_chunks(sheet: &Sheet, rows: &[u32]) -> Vec<Vec<u32>> {
    let mut chunks: Vec<Vec<u32>> = Vec::new();
    let mut current: Vec<u32> = Vec::new();
    for &row in rows {
        if !current.is_empty() && sheet.row_breaks.contains(&row) {
            chunks.push(std::mem::take(&mut current));
        }
        current.push(row);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}
