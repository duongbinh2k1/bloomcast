//! Workbook → Typst markup, laid out the way Excel prints a sheet: the
//! print area (or the used range) at the sheet's scale or fit-to-page,
//! columns split across pages left to right, rows flowing down with title
//! rows repeated, manual page breaks, cells as table cells with their
//! fills, borders, alignment, fonts and number formats; text that does not
//! wrap runs over empty neighbours and is clipped by full ones.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use super::area::{print_blocks, prints_something};
use super::formula::{Evaluator, Value};
use super::hf::HeaderFooter;
use super::numfmt;
use super::style::{
    self, Dash, Dxf, Edge, Font, Format, Horizontal, Rgb, Script, Underline, Vertical,
};
use super::{Area, Cell, Sheet, Workbook, conditional, drawing, pages};
use crate::fonts::FontSet;

pub struct Generated {
    pub source: String,
    /// Fonts replaced by another family (`from → to`).
    pub substitutions: BTreeSet<String>,
    pub approximations: BTreeSet<&'static str>,
    pub unsupported: BTreeSet<&'static str>,
    /// Where the source can be cut into parts laid out on their own, in
    /// order (the first at 0).
    pub cuts: Vec<Cut>,
    /// Whether a header or footer shows page numbers.
    pub page_numbers: bool,
}

/// A place the source can be cut: the next part starts on a new page.
#[derive(Debug, Clone)]
pub struct Cut {
    /// Byte offset in `source`.
    pub at: usize,
    /// Page set-up the part needs ahead of it: `None` when it starts a
    /// sheet, whose set-up it holds.
    pub setup: Option<String>,
    /// The page number the part starts its sheet at, when the sheet sets
    /// its first page number.
    pub first_number: Option<i64>,
    /// The part is a page planned ahead: it takes exactly one page.
    pub planned: bool,
}

/// The preamble every part of a workbook's source starts with. Rows never
/// break across pages, as in Excel.
pub const PREAMBLE: &str = "#set text(top-edge: \"ascender\", bottom-edge: \"descender\", hyphenate: false, lang: \"en\")\n\
     #set par(leading: 0pt, spacing: 0pt, justify: false)\n\
     #set block(spacing: 0pt)\n\
     #set table.cell(breakable: false)\n";

/// Markup for the number of the last page, written in headers and footers;
/// a part laid out on its own has it replaced by the number.
pub const LAST_PAGE: &str = "#context counter(page).final().first()";

/// Space between a cell's border and its text, points.
const PAD_X: f64 = 1.5;
const PAD_Y: f64 = 0.75;
/// One indent level.
const INDENT: f64 = 7.5;

/// A length in points.
pub fn pt(value: f64) -> String {
    let rounded = round_pt(value);
    if rounded == rounded.trunc() {
        format!("{}pt", rounded as i64)
    } else {
        format!("{rounded}pt")
    }
}

/// A length as `pt` writes it: to a hundredth of a point.
fn round_pt(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Text as Typst markup (a string literal, line breaks kept).
pub fn literal(text: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("#linebreak()");
        }
        if line.is_empty() {
            continue;
        }
        out.push_str("#\"");
        for c in line.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\r' => {}
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        out.push('"');
    }
    out
}

fn colour(rgb: Rgb) -> String {
    format!("rgb(\"{}\")", rgb.hex())
}

/// `paginate`: cut tables into a table a page where row heights allow
/// (see `Gen::plan_pages`), leaving out pages that print nothing.
pub fn generate(book: &Workbook, fonts: &FontSet, paginate: bool) -> Generated {
    let mut g = Gen::new(book, fonts, paginate);
    g.out.push_str(PREAMBLE);
    for index in 0..book.sheets.len() {
        g.sheet(index);
    }
    if g.pages == 0 {
        // Nothing to print: one blank page, as a PDF needs a page.
        g.out.push_str("#box()\n");
    }
    Generated {
        source: g.out,
        substitutions: g.substitutions,
        approximations: g.approximations,
        unsupported: g.unsupported,
        cuts: g.cuts,
        page_numbers: g.page_numbers,
    }
}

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

/// Something drawn over a cell: its offset (scaled points) and markup.
type Overlay = (f64, f64, String);

struct Gen<'a> {
    book: &'a Workbook,
    paginate: bool,
    fonts: &'a FontSet,
    out: String,
    substitutions: BTreeSet<String>,
    approximations: BTreeSet<&'static str>,
    unsupported: BTreeSet<&'static str>,
    evaluator: Evaluator<'a, Workbook>,
    /// Charts to draw from a cell: (sheet, row, column) of the table cell
    /// they start in → their offset from it, size and the chart part.
    overlays: HashMap<(usize, u32, u32), Vec<Overlay>>,
    /// Blocks of pages written so far.
    pages: usize,
    /// Height of one line of text per font name, in em.
    /// (By font name, "" for the default.)
    line_heights: HashMap<String, f64>,
    cuts: Vec<Cut>,
    /// The current `#set page(…)` line.
    setup: String,
    /// Where the sheet being written starts, until its first table, and
    /// the page number it starts at, if it sets one.
    sheet_start: Option<(usize, Option<i64>)>,
    page_numbers: bool,
}

/// What one block of a sheet prints: a page planned ahead, or a table
/// Typst breaks into pages.
struct Page<'p> {
    cols: &'p [u32],
    rows: &'p [u32],
    /// Every row keeps its stored height (see `Gen::keeps_heights`).
    fixed: bool,
    /// The rows were planned to fill one page (see `Gen::plan_pages`).
    planned: bool,
}

/// What a table prints: its columns, title rows and body rows.
struct Block<'s> {
    index: usize,
    sheet: &'s Sheet,
    cols: Vec<u32>,
    /// Every row keeps its stored height (see `Gen::keeps_heights`).
    fixed: bool,
    header: Vec<u32>,
    /// `header` then the body rows: the table's rows by position.
    all_rows: Vec<u32>,
    scale: f64,
}

/// A cell's text, ready to write.
struct Text {
    runs: Vec<(String, Font)>,
    colour: Option<Rgb>,
    /// Right-aligned when the format says General.
    numeric: bool,
    centred: bool,
    number: bool,
}

impl<'a> Gen<'a> {
    fn new(book: &'a Workbook, fonts: &'a FontSet, paginate: bool) -> Self {
        Gen {
            book,
            fonts,
            paginate,
            out: String::new(),
            substitutions: BTreeSet::new(),
            approximations: book.approximations.clone(),
            unsupported: book.unsupported.clone(),
            evaluator: Evaluator::new(book),
            pages: 0,
            line_heights: HashMap::new(),
            cuts: Vec::new(),
            setup: String::new(),
            sheet_start: None,
            page_numbers: false,
            overlays: HashMap::new(),
        }
    }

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
            let format = self.book.styles.format(cell.style).clone();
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

    /// The scale a sheet prints at: its own, or what fits it to its pages.
    fn sheet_scale(&self, sheet: &Sheet, blocks: &[(Vec<u32>, Vec<u32>)]) -> f64 {
        let page = sheet.page;
        let avail_w = (page.width - page.left - page.right).max(36.0);
        let avail_h = (page.height - page.top - page.bottom).max(36.0);
        self.scale(sheet, blocks, avail_w, avail_h)
    }

    fn family(&mut self, name: Option<&str>) -> String {
        let (family, substituted) = self.fonts.resolve(name);
        if substituted && let Some(name) = name {
            self.substitutions.insert(format!("{name} → {family}"));
        }
        family
    }

    fn sheet(&mut self, index: usize) {
        let sheet = &self.book.sheets[index];
        let page = sheet.page;
        let avail_w = (page.width - page.left - page.right).max(36.0);
        // The page's body as Typst gets it, from the rounded page setup.
        let body_h = round_pt(page.height) - round_pt(page.top) - round_pt(page.bottom);
        let blocks = print_blocks(self.book, sheet);
        if blocks.is_empty() {
            return;
        }
        let scale = self.sheet_scale(sheet, &blocks);
        let start = self.out.len();
        self.page_setup(sheet, scale);
        self.sheet_start = Some((start, page.first_page_number));
        if page.center_vertically {
            self.approximations.insert("vertical-centring");
        }
        for (cols, rows) in blocks {
            let groups = column_groups(sheet, &cols, scale, avail_w);
            if page.over_then_down && groups.len() > 1 {
                self.approximations.insert("page-order");
            }
            // Rows are as tall on every column group's pages, so each run of
            // rows between manual breaks is cut into the same pages for all.
            let chunks: Vec<(Vec<Vec<u32>>, bool, bool)> = row_chunks(sheet, &rows)
                .iter()
                .map(|chunk| {
                    let fixed = self.keeps_heights(sheet, &cols, chunk);
                    let (pages, planned) = self.plan_pages(sheet, chunk, scale, body_h, fixed);
                    (pages, fixed, planned)
                })
                .collect();
            for group in &groups {
                for (pages, fixed, planned) in &chunks {
                    for rows in pages {
                        if !prints_something(self.book, sheet, group, rows) {
                            continue;
                        }
                        let page = Page {
                            cols: group,
                            rows,
                            fixed: *fixed,
                            planned: *planned,
                        };
                        self.block(index, sheet, &page, scale);
                    }
                }
            }
        }
    }

    /// The part of each chart that falls in this table's columns and rows,
    /// drawn from the first of its cells there (a merged range's first
    /// cell) and clipped at the table's last column, as Excel cuts a chart
    /// at a page's edge.
    fn chart_overlays(
        &mut self,
        block: &Block<'_>,
        spans: &HashMap<(usize, usize), (usize, usize, Area)>,
    ) {
        let sheet = block.sheet;
        let s = block.scale;
        let rows = &block.all_rows;
        for (n, chart) in sheet.charts.iter().enumerate() {
            let (end_row, end_col) = drawing::chart_end(sheet, chart);
            let col = block
                .cols
                .iter()
                .copied()
                .find(|c| (chart.from.col..=end_col).contains(c));
            let row = rows
                .iter()
                .copied()
                .find(|r| (chart.from.row..=end_row).contains(r));
            let (Some(mut col), Some(mut row)) = (col, row) else {
                continue;
            };
            let (w, h) = drawing::chart_size(sheet, chart);
            // The chart's corner from the cell's, negative when it starts
            // on an earlier page.
            let before = |from: u32, to: u32, size: &dyn Fn(u32) -> f64| {
                if to >= from {
                    -drawing::span(from, to, size)
                } else {
                    drawing::span(to, from, size)
                }
            };
            let mut x =
                chart.from.dx + before(chart.from.col, col, &|c| drawing::col_width(sheet, c));
            let mut y =
                chart.from.dy + before(chart.from.row, row, &|r| drawing::row_height(sheet, r));
            // A cell inside a merged range: draw from the range's first cell.
            if let Some((_, _, area)) = spans
                .values()
                .find(|(_, _, a)| a.contains(row, col) && (a.top, a.left) != (row, col))
            {
                x += drawing::span(area.left, col, |c| drawing::col_width(sheet, c));
                y += drawing::span(area.top, row, |r| drawing::row_height(sheet, r));
                (row, col) = (area.top, area.left);
            }
            // Visible from the cell to the table's right edge.
            let last = block.cols.last().copied().unwrap_or(col);
            let clip = drawing::span(col, last + 1, |c| drawing::col_width(sheet, c));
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
                pt(x.min(clip) * s),
            );
            self.overlays
                .entry((block.index, row, col))
                .or_default()
                .push((0.0, y * s, body));
        }
    }

    /// Chart `n` of sheet `index` drawn `w` × `h` points, with the
    /// workbook's theme and default font and its cells' current values.
    fn chart_markup(&mut self, index: usize, n: usize, w: f64, h: f64) -> String {
        let book = self.book;
        let chart = &book.sheets[index].charts[n];
        let palette = crate::slides::colour::Palette::new(book.theme.clone(), None);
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

    /// Print scale: the sheet's percentage, or what fits the pages asked
    /// for (whole percent, at most 100, at least 10).
    fn scale(&self, sheet: &Sheet, blocks: &[(Vec<u32>, Vec<u32>)], w: f64, h: f64) -> f64 {
        let page = sheet.page;
        let Some((fit_w, fit_h)) = page.fit else {
            return page.scale / 100.0;
        };
        let width = blocks
            .iter()
            .map(|(cols, _)| cols.iter().map(|c| sheet.col(*c).width).sum::<f64>())
            .fold(0.0, f64::max);
        let height: f64 = blocks
            .iter()
            .map(|(_, rows)| rows.iter().map(|r| row_height(sheet, *r)).sum::<f64>())
            .sum();
        let mut s: f64 = 1.0;
        if fit_w > 0 && width > 0.0 {
            s = s.min(f64::from(fit_w) * w / width);
        }
        if fit_h > 0 && height > 0.0 {
            s = s.min(f64::from(fit_h) * h / height);
        }
        ((s * 100.0).floor() / 100.0).clamp(0.1, 1.0)
    }

    fn page_setup(&mut self, sheet: &Sheet, scale: f64) {
        let page = sheet.page;
        let base = self.book.styles.default_font().clone();
        let mut header = String::from("none");
        let mut footer = String::from("none");
        let mut ascent = 0.0;
        let mut descent = 0.0;
        for (text, top) in [(&sheet.header, true), (&sheet.footer, false)] {
            let Some(text) = text else { continue };
            let hf = HeaderFooter::parse(text, &base);
            if hf.unsupported {
                self.unsupported.insert("header-fields");
            }
            if hf.is_empty() {
                continue;
            }
            let line = hf.line_height(base.size);
            let families: HashMap<Option<String>, String> = HashMap::new();
            let mut cache = families;
            let mut resolve = |name: Option<&str>| -> String {
                if let Some(f) = cache.get(&name.map(str::to_string)) {
                    return f.clone();
                }
                let family = self.family(name);
                let quoted = format!("\"{}\"", family.replace('"', ""));
                cache.insert(name.map(str::to_string), quoted.clone());
                quoted
            };
            // Resolve every font first: the markup writer takes a plain closure.
            let mut names: Vec<Option<String>> = vec![base.name.clone()];
            names.extend(font_names(text));
            for name in &names {
                resolve(name.as_deref());
            }
            let lookup = |name: Option<&str>| {
                cache
                    .get(&name.map(str::to_string))
                    .or_else(|| cache.get(&base.name))
                    .cloned()
                    .unwrap_or_else(|| "\"Liberation Sans\"".to_string())
            };
            if top {
                header = hf.markup(1.0, &sheet.name, &lookup, "bottom");
                ascent = (page.top - page.header - line).max(0.0);
            } else {
                footer = hf.markup(1.0, &sheet.name, &lookup, "top");
                descent = (page.bottom - page.footer - line).max(0.0);
            }
        }
        let _ = scale;
        if header.contains("counter(page)") || footer.contains("counter(page)") {
            self.page_numbers = true;
        }
        self.setup = format!(
            "#set page(width: {}, height: {}, margin: (left: {}, right: {}, top: {}, bottom: {}), header: {header}, footer: {footer}, header-ascent: {}, footer-descent: {})\n",
            pt(page.width),
            pt(page.height),
            pt(page.left),
            pt(page.right),
            pt(page.top),
            pt(page.bottom),
            pt(ascent),
            pt(descent),
        );
        self.out.push_str(&self.setup);
        if let Some(first) = page.first_page_number {
            let _ = writeln!(self.out, "#counter(page).update({first})");
        }
    }

    fn block(&mut self, index: usize, sheet: &Sheet, page: &Page<'_>, scale: f64) {
        let (cols, rows, fixed) = (page.cols, page.rows, page.fixed);
        let cut = match self.sheet_start.take() {
            Some((at, first_number)) => Cut {
                at,
                setup: None,
                first_number,
                planned: page.planned,
            },
            None => Cut {
                at: self.out.len(),
                setup: Some(self.setup.clone()),
                first_number: None,
                planned: page.planned,
            },
        };
        self.cuts.push(cut);
        if self.pages > 0 {
            self.out.push_str("#pagebreak(weak: true)\n");
        }
        self.pages += 1;
        // Title rows: printed at the top of every page of the block.
        let (before, header, body) = match sheet.title_rows {
            Some((t0, t1)) => {
                let titles = title_rows(sheet);
                let first = rows.first().copied().unwrap_or(0);
                if titles.is_empty() || first > t1 {
                    (Vec::new(), titles, rows.to_vec())
                } else if rows.iter().any(|r| (t0..=t1).contains(r)) {
                    let before: Vec<u32> = rows.iter().copied().filter(|r| *r < t0).collect();
                    let body: Vec<u32> = rows.iter().copied().filter(|r| *r > t1).collect();
                    let header: Vec<u32> = rows
                        .iter()
                        .copied()
                        .filter(|r| (t0..=t1).contains(r))
                        .collect();
                    (before, header, body)
                } else {
                    (Vec::new(), Vec::new(), rows.to_vec())
                }
            }
            None => (Vec::new(), Vec::new(), rows.to_vec()),
        };
        let centred = sheet.page.center_horizontally;
        if centred {
            self.out.push_str("#align(center)[\n");
        }
        if !before.is_empty() {
            let block = Block {
                index,
                sheet,
                cols: cols.to_vec(),
                fixed,
                header: Vec::new(),
                all_rows: before,
                scale,
            };
            self.table(&block);
        }
        if !header.is_empty() || !body.is_empty() {
            let block = Block {
                index,
                sheet,
                cols: cols.to_vec(),
                fixed,
                all_rows: header.iter().chain(&body).copied().collect(),
                header,
                scale,
            };
            self.table(&block);
        }
        if centred {
            self.out.push_str("]\n");
        }
    }

    fn table(&mut self, block: &Block<'_>) {
        let sheet = block.sheet;
        let s = block.scale;
        let all_rows = &block.all_rows;
        let x_of: HashMap<u32, usize> = block
            .cols
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i))
            .collect();
        let y_of: HashMap<u32, usize> = all_rows.iter().enumerate().map(|(i, r)| (*r, i)).collect();
        let header_len = block.header.len();
        let widths: Vec<String> = block
            .cols
            .iter()
            .map(|c| pt(sheet.col(*c).width * s))
            .collect();
        // A row Excel did not size by hand grows to fit its text; one
        // whose text all fits on a line keeps its stored height, which saves
        // Typst measuring it (a third of the layout time of a long sheet).
        let auto_rows: Vec<bool> = all_rows
            .iter()
            .map(|r| {
                !block.fixed && !sheet.row(*r).custom && self.row_may_grow(sheet, &block.cols, *r)
            })
            .collect();
        let heights: Vec<String> = all_rows
            .iter()
            .zip(&auto_rows)
            .map(|(r, auto)| {
                if *auto {
                    "auto".to_string()
                } else {
                    pt(row_height(sheet, *r) * s)
                }
            })
            .collect();
        let stroke = if sheet.page.grid_lines {
            format!("{} + rgb(\"#000000\")", pt(0.25 * s))
        } else {
            "none".to_string()
        };
        // Merged ranges cut to this table: anchor position → spans.
        let mut spans: HashMap<(usize, usize), (usize, usize, Area)> = HashMap::new();
        let mut covered: BTreeSet<(usize, usize)> = BTreeSet::new();
        for merge in &sheet.merges {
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
            if ys.len()
                < (merge.top..=merge.bottom)
                    .filter(|r| y_of.contains_key(r))
                    .count()
            {
                self.approximations.insert("split-merges");
            }
            let colspan = xs.len();
            let rowspan = ys.len();
            for &y in &ys {
                for &x in &xs {
                    covered.insert((x, y));
                }
            }
            covered.remove(&(x0, y0));
            spans.insert((x0, y0), (colspan, rowspan, *merge));
        }
        self.chart_overlays(block, &spans);
        let mut header_cells = String::new();
        let mut body_cells = String::new();
        for (y, &row) in all_rows.iter().enumerate() {
            let mut strut_done = !auto_rows[y];
            for (x, &col) in block.cols.iter().enumerate() {
                if covered.contains(&(x, y)) {
                    continue;
                }
                let span = spans.get(&(x, y)).copied();
                let (colspan, rowspan, area) = span.unwrap_or((
                    1,
                    1,
                    Area {
                        top: row,
                        left: col,
                        bottom: row,
                        right: col,
                    },
                ));
                let strut = if strut_done || rowspan > 1 {
                    None
                } else {
                    strut_done = true;
                    Some(row_height(sheet, row) * s)
                };
                let cell = self.cell(block, x, y, colspan, rowspan, area, strut);
                if let Some(cell) = cell {
                    let target = if y < header_len {
                        &mut header_cells
                    } else {
                        &mut body_cells
                    };
                    target.push_str(&cell);
                    target.push_str(",\n");
                }
            }
        }
        let _ = writeln!(
            self.out,
            "#table(columns: ({}), rows: ({}), inset: 0pt, stroke: {stroke}, align: left + bottom,",
            join_lengths(&widths),
            join_lengths(&heights),
        );
        if header_len > 0 {
            let _ = writeln!(self.out, "table.header(repeat: true,\n{header_cells}),");
        }
        self.out.push_str(&body_cells);
        self.out.push_str(")\n");
    }

    #[allow(clippy::too_many_arguments)]
    fn cell(
        &mut self,
        block: &Block<'_>,
        x: usize,
        y: usize,
        colspan: usize,
        rowspan: usize,
        area: Area,
        strut: Option<f64>,
    ) -> Option<String> {
        let sheet = block.sheet;
        let s = block.scale;
        let (row, col) = (area.top, area.left);
        let data = sheet.cells.get(&(row, col));
        let format = self.book.styles.format(data.map_or(0, |c| c.style)).clone();
        let dxf = match conditional::formats(self.book, &mut self.evaluator, block.index, row, col)
        {
            Ok(d) => d,
            Err(_) => {
                self.unsupported.insert("conditional-formats");
                None
            }
        };
        if dxf.as_ref().is_some_and(|d| d.border) {
            self.approximations.insert("conditional-borders");
        }
        let fill = dxf.as_ref().and_then(|d| d.fill).or(format.fill);
        // Edges of a merged range come from the cells along them.
        let edge_format = |r: u32, c: u32| {
            let style = sheet.cells.get(&(r, c)).map_or(0, |cell| cell.style);
            self.book.styles.format(style).border
        };
        let border = style::Border {
            left: format.border.left,
            top: format.border.top,
            right: edge_format(area.top, area.right).right,
            bottom: edge_format(area.bottom, area.left).bottom,
        };
        let text = data.and_then(|cell| self.text(cell, &format, dxf.as_ref()));
        if text.is_some() && format.rotation != 0 {
            self.unsupported.insert("rotated-text");
        }
        let has_border = [border.left, border.right, border.top, border.bottom]
            .iter()
            .any(|e| e.width > 0.0);
        let overlays = self
            .overlays
            .remove(&(block.index, row, col))
            .unwrap_or_default();
        if text.is_none() && fill.is_none() && !has_border && strut.is_none() && overlays.is_empty()
        {
            return None;
        }
        let width: f64 = block.cols[x..x + colspan]
            .iter()
            .map(|c| sheet.col(*c).width)
            .sum::<f64>()
            * s;
        let height: f64 = {
            block.all_rows[y..y + rowspan]
                .iter()
                .map(|r| row_height(sheet, *r))
                .sum::<f64>()
                * s
        };
        let mut attrs = format!("x: {x}, y: {y}");
        if colspan > 1 {
            let _ = write!(attrs, ", colspan: {colspan}");
        }
        if rowspan > 1 {
            let _ = write!(attrs, ", rowspan: {rowspan}");
        }
        let mut look = Vec::new();
        if let Some(fill) = fill {
            look.push(format!("fill: {}", colour(fill)));
        }
        let strokes = strokes(&border, s);
        if !strokes.is_empty() {
            look.push(format!("stroke: ({strokes})"));
        }
        let mut content = String::new();
        // The text's inset moves what the cell holds; charts undo it.
        let mut inset = (0.0, 0.0);
        if let Some(text) = text {
            let horizontal = match format.horizontal {
                Horizontal::General if text.centred => "center",
                Horizontal::General if text.numeric => "right",
                Horizontal::General | Horizontal::Left => "left",
                Horizontal::Fill => {
                    self.approximations.insert("fill-alignment");
                    "left"
                }
                Horizontal::Justify => "left",
                Horizontal::Center | Horizontal::CenterContinuous => "center",
                Horizontal::Right => "right",
            };
            let vertical = match format.vertical {
                Vertical::Top => "top",
                Vertical::Center => "horizon",
                Vertical::Bottom => "bottom",
            };
            let indent = f64::from(format.indent) * INDENT * s;
            let (pad_left, pad_right) = match horizontal {
                "left" => (PAD_X * s + indent, PAD_X * s),
                "right" => (PAD_X * s, PAD_X * s + indent),
                _ => (PAD_X * s, PAD_X * s),
            };
            look.push(format!(
                "align: {horizontal} + {vertical}, inset: (left: {}, right: {}, y: {})",
                pt(pad_left),
                pt(pad_right),
                pt(PAD_Y * s)
            ));
            inset = (pad_left, PAD_Y * s);
            let avail = (width - pad_left - pad_right).max(0.0);
            content = self.content(
                block, x, y, colspan, &text, &format, avail, height, horizontal, vertical,
            );
            if format.horizontal == Horizontal::Justify {
                content = format!("#par(justify: true)[{content}]");
            }
        }
        for (dx, dy, body) in overlays {
            let _ = write!(
                content,
                "#place(top + left, dx: {}, dy: {}, {body})",
                pt(dx - inset.0),
                pt(dy - inset.1)
            );
        }
        if let Some(h) = strut {
            content = if content.is_empty() {
                format!("#box(height: {})", pt(h))
            } else {
                // The row is at least as tall as Excel stored it.
                format!(
                    "#grid(columns: (0pt, 1fr), align: horizon, box(height: {}), [{content}])",
                    pt(h - 2.0 * PAD_Y * s)
                )
            };
        }
        for part in look {
            let _ = write!(attrs, ", {part}");
        }
        Some(format!("table.cell({attrs})[{content}]"))
    }

    /// The value shown in a cell, formatted.
    fn text(&mut self, cell: &super::Cell, format: &Format, dxf: Option<&Dxf>) -> Option<Text> {
        let mut font = format.font.clone();
        if let Some(d) = dxf {
            font.bold = d.bold.unwrap_or(font.bold);
            font.italic = d.italic.unwrap_or(font.italic);
            font.strike = d.strike.unwrap_or(font.strike);
            font.underline = d.underline.unwrap_or(font.underline);
            font.colour = d.colour.or(font.colour);
        }
        let code = dxf
            .and_then(|d| d.number.clone())
            .unwrap_or_else(|| format.number.clone());
        let (shown, colour, numeric, centred, number) = match &cell.value {
            Value::Empty => return None,
            Value::Number(n) => match numfmt::number(*n, &code, self.book.date1904) {
                Ok(shown) => (shown.text, shown.colour, true, false, true),
                Err(_) => {
                    self.unsupported.insert("number-formats");
                    (numfmt::general(*n), None, true, false, true)
                }
            },
            Value::Text(t) => {
                if let Some(runs) = &cell.runs
                    && !runs.is_empty()
                {
                    let runs = runs
                        .iter()
                        .map(|r| {
                            let f = r.props.as_ref().map_or_else(
                                || font.clone(),
                                |p| style::run_font(p, &font, &self.book.theme),
                            );
                            (r.text.clone(), f)
                        })
                        .collect();
                    return Some(Text {
                        runs,
                        colour: None,
                        numeric: false,
                        centred: false,
                        number: false,
                    });
                }
                let shown = numfmt::text(t, &code);
                (shown.text, shown.colour, false, false, false)
            }
            Value::Bool(b) => (
                if *b { "TRUE" } else { "FALSE" }.to_string(),
                None,
                false,
                true,
                false,
            ),
            Value::Error(e) => ((*e).to_string(), None, false, true, false),
        };
        if shown.is_empty() {
            return None;
        }
        // A colour from the conditional format wins over the number format's.
        let colour = dxf.and_then(|d| d.colour).or(colour);
        Some(Text {
            runs: vec![(shown, font)],
            colour,
            numeric,
            centred,
            number,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        block: &Block<'_>,
        x: usize,
        y: usize,
        colspan: usize,
        text: &Text,
        format: &Format,
        avail: f64,
        height: f64,
        horizontal: &str,
        vertical: &str,
    ) -> String {
        let s = block.scale;
        if format.wrap {
            return self.runs(&text.runs, text.colour, s, false);
        }
        let natural = self.measure(&text.runs) * s;
        if natural <= avail + 0.01 {
            return self.runs(&text.runs, text.colour, s, true);
        }
        if format.shrink {
            let factor = (avail / natural).max(0.1);
            return self.runs(&text.runs, text.colour, s * factor, true);
        }
        if text.number {
            // Excel fills a number that does not fit with #.
            let code = &format.number;
            if !code.eq_ignore_ascii_case("general") {
                let hash_width = self.measure(&[("#".to_string(), text.runs[0].1.clone())]) * s;
                let count = if hash_width > 0.0 {
                    (avail / hash_width).floor() as usize
                } else {
                    1
                };
                let filled = vec![("#".repeat(count.max(1)), text.runs[0].1.clone())];
                return self.runs(&filled, text.colour, s, true);
            }
        }
        // Text runs over the empty cells beside it, and stops at a full one.
        let (left, right) = self.free_space(block, x, y, colspan);
        let (box_width, place) = match horizontal {
            "right" => (avail + left, "right"),
            "center" => (avail + 2.0 * left.min(right), "center"),
            _ => (avail + right, "left"),
        };
        let body = self.runs(&text.runs, text.colour, s, true);
        format!(
            "#place({place} + {vertical}, box(width: {}, height: {}, clip: true, align({place} + {vertical}, box(width: {})[{body}])))",
            pt(box_width),
            pt((height - 2.0 * PAD_Y * s).max(0.0)),
            pt(natural.max(box_width) + 1.0),
        )
    }

    /// Width of the empty cells to the left and right of a cell in this
    /// table, up to the first one that holds something.
    fn free_space(&self, block: &Block<'_>, x: usize, y: usize, colspan: usize) -> (f64, f64) {
        let sheet = block.sheet;
        let row = block.all_rows[y];
        let empty = |col: u32| {
            let merged = sheet.merges.iter().any(|m| m.contains(row, col));
            let full = sheet.cells.get(&(row, col)).is_some_and(|c| {
                !matches!(c.value, Value::Empty) && c.value != Value::Text(String::new())
            });
            !merged && !full
        };
        let mut left = 0.0;
        for c in block.cols[..x].iter().rev() {
            if !empty(*c) {
                break;
            }
            left += sheet.col(*c).width;
        }
        let mut right = 0.0;
        for c in &block.cols[(x + colspan).min(block.cols.len())..] {
            if !empty(*c) {
                break;
            }
            right += sheet.col(*c).width;
        }
        (left * block.scale, right * block.scale)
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

    /// Whether a row's text may need more than its stored height.
    /// `cols` in order; only the row's own cells are looked at, as a wide
    /// sheet has far more columns than cells in a row.
    fn row_may_grow(&mut self, sheet: &Sheet, cols: &[u32], row: u32) -> bool {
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

    fn measure(&self, runs: &[(String, Font)]) -> f64 {
        runs.iter()
            .map(|(text, font)| {
                let (family, _) = self.fonts.resolve(font.name.as_deref());
                let em = self
                    .fonts
                    .advance(&family, font.bold, text)
                    .unwrap_or(text.chars().count() as f64 * 0.55);
                em * font.size
            })
            .sum()
    }

    /// Typst markup of text runs; `single_line` keeps it on one line.
    fn runs(
        &mut self,
        runs: &[(String, Font)],
        colour: Option<Rgb>,
        scale: f64,
        single_line: bool,
    ) -> String {
        let mut out = String::new();
        for (text, font) in runs {
            let text = if single_line {
                // No break opportunities: spaces become no-break spaces.
                text.replace(['\n', '\r'], " ").replace(' ', "\u{a0}")
            } else {
                text.clone()
            };
            let family = self.family(font.name.as_deref());
            let fill = colour.or(font.colour);
            let style = format!(
                "text(font: \"{}\", size: {}{}{}{})",
                family.replace('"', ""),
                pt(font.size * scale),
                if font.bold { ", weight: \"bold\"" } else { "" },
                if font.italic {
                    ", style: \"italic\""
                } else {
                    ""
                },
                fill.map(|c| format!(", fill: {}", colour_markup(c)))
                    .unwrap_or_default(),
            );
            let mut piece = format!("#{style}[{}]", literal(&text));
            match font.underline {
                Underline::None => {}
                Underline::Single => piece = format!("#underline[{piece}]"),
                Underline::Double => {
                    self.approximations.insert("double-underline");
                    piece = format!("#underline[{piece}]");
                }
            }
            if font.strike {
                piece = format!("#strike[{piece}]");
            }
            match font.script {
                Script::Baseline => {}
                Script::Super => piece = format!("#super[{piece}]"),
                Script::Sub => piece = format!("#sub[{piece}]"),
            }
            out.push_str(&piece);
        }
        out
    }
}

fn colour_markup(rgb: Rgb) -> String {
    colour(rgb)
}

fn join_lengths(items: &[String]) -> String {
    if items.len() == 1 {
        format!("{},", items[0])
    } else {
        items.join(", ")
    }
}

fn strokes(border: &style::Border, scale: f64) -> String {
    let mut parts = Vec::new();
    for (side, edge) in [
        ("left", border.left),
        ("right", border.right),
        ("top", border.top),
        ("bottom", border.bottom),
    ] {
        if edge.width > 0.0 {
            parts.push(format!("{side}: {}", stroke(edge, scale)));
        }
    }
    parts.join(", ")
}

fn stroke(edge: Edge, scale: f64) -> String {
    let paint = colour(edge.colour.unwrap_or(Rgb::BLACK));
    let thickness = pt(edge.width * scale.max(0.5));
    match edge.dash {
        Dash::Solid => format!("{thickness} + {paint}"),
        Dash::Dashed => format!("(paint: {paint}, thickness: {thickness}, dash: \"dashed\")"),
        Dash::Dotted => format!("(paint: {paint}, thickness: {thickness}, dash: \"dotted\")"),
        Dash::Mixed => format!("(paint: {paint}, thickness: {thickness}, dash: \"dash-dotted\")"),
    }
}

/// The sheet's title rows that are not hidden.
fn title_rows(sheet: &Sheet) -> Vec<u32> {
    sheet
        .title_rows
        .map(|(t0, t1)| (t0..=t1).filter(|r| !sheet.row(*r).hidden).collect())
        .unwrap_or_default()
}

/// Height of a row as Excel stores it, points.
fn row_height(sheet: &Sheet, row: u32) -> f64 {
    sheet.row(row).height.unwrap_or(sheet.default_row)
}

/// Columns split into pages: as many as fit the printable width, and a
/// new page at each manual column break.
fn column_groups(sheet: &Sheet, cols: &[u32], scale: f64, avail: f64) -> Vec<Vec<u32>> {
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

/// Font names a header or footer asks for with `&"Name,Style"`.
fn font_names(text: &str) -> Vec<Option<String>> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("&\"") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('"') else { break };
        let spec = &after[..end];
        let name = spec.split(',').next().unwrap_or_default();
        if !name.is_empty() && name != "-" {
            names.push(Some(name.to_string()));
        }
        rest = &after[end + 1..];
    }
    names
}
