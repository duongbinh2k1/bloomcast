//! Charts drawn over a sheet's cells, cut to the table they fall in.

use super::table::Spans;
use super::{Block, Gen};
use crate::drawingml::Palette;
use crate::markup::pt;
use crate::sheet::drawing::{self, SheetChart};

impl Gen<'_> {
    /// The part of each chart that falls in this table's columns and rows,
    /// drawn from the first of its cells there (a merged range's first
    /// cell) and clipped at the table's last column, as Excel cuts a chart
    /// at a page's edge.
    pub(super) fn chart_overlays(&mut self, block: &Block<'_>, spans: &Spans) {
        let sheet = block.sheet;
        let s = block.scale;
        for (n, chart) in sheet.charts.iter().enumerate() {
            let Some(anchor) = anchor(block, spans, chart) else {
                continue;
            };
            let (w, h) = drawing::chart_size(sheet, chart);
            // Visible from the cell to the table's right edge.
            let last = block.cols.last().copied().unwrap_or(anchor.col);
            let clip = drawing::span(anchor.col, last + 1, |c| drawing::col_width(sheet, c));
            let mut markup = self.chart_markup(block.index, n, w, h);
            if (s - 1.0).abs() > 1e-6 {
                markup = format!(
                    "scale({}%, origin: top + left, reflow: true, {markup})",
                    (s * 10_000.0).round() / 100.0
                );
            }
            let body = format!(
                "box(width: {}, height: {}, clip: true, place(top + left, dx: {}, {markup}))",
                pt(clip * s),
                pt(h * s),
                pt(anchor.x.min(clip) * s),
            );
            self.overlays
                .entry((block.index, anchor.row, anchor.col))
                .or_default()
                .push((0.0, anchor.y * s, body));
        }
    }

    /// Chart `n` of sheet `index` drawn `w` × `h` points, with the
    /// workbook's theme and default font and its cells' current values.
    fn chart_markup(&mut self, index: usize, n: usize, w: f64, h: f64) -> String {
        let book = self.book;
        let chart = &book.sheets[index].charts[n];
        let palette = Palette::new(book.theme.clone(), None);
        let default_font = book.styles.default_font();
        let lookup = |reference: &str| drawing::cells(book, index, reference);
        let host = crate::chart::Host {
            fonts: self.fonts,
            palette: &palette,
            major: default_font.name.as_deref(),
            minor: default_font.name.as_deref(),
            size: 10.0,
            cells: Some(&lookup),
        };
        match crate::chart::markup(&chart.part, &chart.xml, w, h, &host) {
            Ok(markup) => markup,
            Err(feature) => {
                self.unsupported.insert(feature);
                format!("box(width: {}, height: {})", pt(w), pt(h))
            }
        }
    }
}

/// The table cell a chart is drawn from, and the chart's corner from the
/// cell's (points, unscaled).
struct Anchor {
    row: u32,
    col: u32,
    x: f64,
    y: f64,
}

/// Where a chart is drawn from in a table: the first of its cells there
/// (a merged range's first cell); `None` when none of them is in it.
fn anchor(block: &Block<'_>, spans: &Spans, chart: &SheetChart) -> Option<Anchor> {
    let sheet = block.sheet;
    let (end_row, end_col) = drawing::chart_end(sheet, chart);
    let col = block
        .cols
        .iter()
        .copied()
        .find(|c| (chart.from.col..=end_col).contains(c))?;
    let row = block
        .all_rows
        .iter()
        .copied()
        .find(|r| (chart.from.row..=end_row).contains(r))?;
    // The chart's corner from the cell's, negative when it starts on an
    // earlier page.
    let before = |from: u32, to: u32, size: &dyn Fn(u32) -> f64| {
        if to >= from {
            -drawing::span(from, to, size)
        } else {
            drawing::span(to, from, size)
        }
    };
    let mut anchor = Anchor {
        row,
        col,
        x: chart.from.dx + before(chart.from.col, col, &|c| drawing::col_width(sheet, c)),
        y: chart.from.dy + before(chart.from.row, row, &|r| drawing::row_height(sheet, r)),
    };
    // A cell inside a merged range: draw from the range's first cell.
    if let Some((_, _, area)) = spans
        .values()
        .find(|(_, _, a)| a.contains(row, col) && (a.top, a.left) != (row, col))
    {
        anchor.x += drawing::span(area.left, col, |c| drawing::col_width(sheet, c));
        anchor.y += drawing::span(area.top, row, |r| drawing::row_height(sheet, r));
        (anchor.row, anchor.col) = (area.top, area.left);
    }
    Some(anchor)
}
