//! Charts, pictures and shapes drawn over a sheet's cells, cut to the
//! table they fall in.

use super::table::Spans;
use super::{Block, Gen};
use crate::drawingml::{DrawingPart, Palette};
use crate::markup::pt;
use crate::sheet::drawing::{self, Content, SheetDrawing};
use crate::slides::anchored;

impl Gen<'_> {
    /// The part of each drawing that falls in this table's columns and
    /// rows, drawn from the first of its cells there (a merged range's
    /// first cell) and clipped at the table's last column, as Excel cuts a
    /// drawing at a page's edge.
    pub(super) fn drawing_overlays(&mut self, block: &Block<'_>, spans: &Spans) {
        let sheet = block.sheet;
        let s = block.scale;
        for (n, item) in sheet.drawings.iter().enumerate() {
            let Some(anchor) = anchor(block, spans, item) else {
                continue;
            };
            let (w, h) = drawing::size_of(sheet, item);
            // Visible from the cell to the table's right edge.
            let last = block.cols.last().copied().unwrap_or(anchor.col);
            let clip = drawing::span(anchor.col, last + 1, |c| drawing::col_width(sheet, c));
            let mut markup = match &item.content {
                Content::Chart { .. } => self.chart_markup(block.index, n, w, h),
                Content::Objects { part, anchor } => {
                    self.objects_markup(block.index, part, *anchor, w, h)
                }
            };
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
        let Content::Chart { part, xml } = &book.sheets[index].drawings[n].content else {
            return format!("box(width: {}, height: {})", pt(w), pt(h));
        };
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
        match crate::chart::markup(part, xml, w, h, &host) {
            Ok(markup) => markup,
            Err(feature) => {
                self.unsupported.insert(feature);
                format!("box(width: {}, height: {})", pt(w), pt(h))
            }
        }
    }
}

impl Gen<'_> {
    /// The picture, shape, group or connector of anchor `anchor` drawn
    /// `w` × `h` points, its pictures added to the workbook's files.
    fn objects_markup(
        &mut self,
        index: usize,
        part: &DrawingPart,
        anchor: usize,
        w: f64,
        h: f64,
    ) -> String {
        let Some(element) = part.anchor(anchor) else {
            return format!("box(width: {}, height: {})", pt(w), pt(h));
        };
        let prefix = format!("sheet{index}-drawing{anchor}/");
        let source = anchored::Source {
            parts: &part.media,
            layer: &part.layer,
            design: &self.book.design,
            fonts: self.fonts,
            media_prefix: &prefix,
            text_boxes: &[],
        };
        let drawn = anchored::draw(&source, element, (w, h));
        self.files.extend(drawn.files);
        self.substitutions.extend(drawn.substitutions);
        self.approximations.extend(drawn.approximations);
        self.unsupported.extend(drawn.unsupported);
        drawn.markup
    }
}

/// The table cell a drawing is drawn from, and the chart's corner from the
/// cell's (points, unscaled).
struct Anchor {
    row: u32,
    col: u32,
    x: f64,
    y: f64,
}

/// Where a chart is drawn from in a table: the first of its cells there
/// (a merged range's first cell); `None` when none of them is in it.
fn anchor(block: &Block<'_>, spans: &Spans, chart: &SheetDrawing) -> Option<Anchor> {
    let sheet = block.sheet;
    let (end_row, end_col) = drawing::end_of(sheet, chart);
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
