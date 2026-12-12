//! DocModel → Typst source. User text always goes in as code-mode strings
//! (`#"…"`), so only `\` and `"` need escaping (docs/13 §5). Paragraph and
//! block spacing are switched off and Word's gaps emitted as explicit `#v`:
//! at each boundary the larger of the `w:after` above and `w:before` below.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::fonts::FontSet;
use crate::model::{
    Align, Anchor, Block, Cell, CellAlign, Document, FieldKind, Floating, HeaderFooters, Image,
    Inline, Label, LabelSuffix, LineSpacing, PageSetup, Paragraph, Placement, PositionFrom,
    RunProps, TabKind, Table, TableBorders, VerticalAlign,
};

pub struct Generated {
    pub source: String,
    /// Word fonts that were replaced by another family (`from → to`).
    pub substitutions: BTreeSet<String>,
    /// Things rendered only approximately (e.g. tab stops).
    pub approximations: BTreeSet<&'static str>,
}

pub fn generate(document: &Document, fonts: &FontSet) -> Generated {
    let mut generator = Generator {
        fonts,
        out: String::with_capacity(4096 + document.blocks.len() * 256),
        substitutions: BTreeSet::new(),
        approximations: BTreeSet::new(),
        cell_width: None,
        page: document.page,
    };
    generator.preamble(document);
    generator.blocks(&document.blocks, true);
    Generated {
        source: generator.out,
        substitutions: generator.substitutions,
        approximations: generator.approximations,
    }
}

struct Generator<'a> {
    fonts: &'a FontSet,
    out: String,
    substitutions: BTreeSet<String>,
    approximations: BTreeSet<&'static str>,
    /// Text width of the table cell being written, in points.
    cell_width: Option<f64>,
    page: PageSetup,
}

/// A length in points, short and exact enough for layout.
fn pt(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == rounded.trunc() {
        format!("{}pt", rounded as i64)
    } else {
        format!("{rounded}pt")
    }
}

/// A Typst string literal.
fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Generator<'_> {
    fn preamble(&mut self, document: &Document) {
        let page = &document.page;
        let (default_font, _) = self.fonts.resolve(None);
        let _ = writeln!(
            self.out,
            "#set page(width: {}, height: {}, margin: (top: {}, right: {}, bottom: {}, left: {}))",
            pt(page.width),
            pt(page.height),
            pt(page.margin_top),
            pt(page.margin_right),
            pt(page.margin_bottom),
            pt(page.margin_left),
        );
        self.headers_and_footers(document);
        if let Some(start) = page.number_start.filter(|s| *s != 1) {
            let _ = writeln!(self.out, "#counter(page).update({start})");
        }
        let _ = writeln!(
            self.out,
            "#set text(font: {}, size: 10pt, lang: \"vi\", hyphenate: false, top-edge: \"ascender\", bottom-edge: \"descender\")",
            string(&default_font)
        );
        self.out.push_str(
            "#set par(spacing: 0pt, leading: 0pt, justify: false)\n#set block(spacing: 0pt)\n\
             #set footnote.entry(separator: line(length: 144pt, stroke: 0.5pt), clearance: 12pt, gap: 2pt, indent: 0pt)\n",
        );
    }

    /// Word's header and footer stories as Typst page header/footer: the
    /// header hangs from `w:header` below the page top, the footer stands on
    /// `w:footer` above the page bottom, inside the margins.
    fn headers_and_footers(&mut self, document: &Document) {
        if document.headers.is_empty() && document.footers.is_empty() {
            return;
        }
        let page = document.page;
        let header = self.story_switch(&document.headers, &page);
        let footer = self.story_switch(&document.footers, &page);
        let top = page.header_distance.min(page.margin_top).max(0.0);
        let bottom = page.footer_distance.min(page.margin_bottom).max(0.0);
        let _ = writeln!(
            self.out,
            "#set page(header-ascent: 0pt, footer-descent: 0pt, \
             header: block(width: 100%, height: 100%, inset: (top: {}), {header}), \
             footer: block(width: 100%, height: 100%, inset: (bottom: {}), align(bottom, {footer})))",
            pt(top),
            pt(bottom),
        );
    }

    /// Code that picks the first, even or default story of a page.
    fn story_switch(&mut self, stories: &HeaderFooters, page: &PageSetup) -> String {
        let mut code = |blocks: &Option<Vec<Block>>| match blocks {
            Some(blocks) => format!("[{}]", self.story(blocks)),
            None => "none".to_string(),
        };
        let default = code(&stories.default);
        let first = if page.title_page {
            code(&stories.first)
        } else {
            default.clone()
        };
        let even = if page.even_and_odd {
            code(&stories.even)
        } else {
            default.clone()
        };
        if first == default && even == default {
            return default;
        }
        format!(
            "context {{ let p = here().page(); if p == 1 {{ {first} }} else if calc.even(p) {{ {even} }} else {{ {default} }} }}"
        )
    }

    /// The Typst markup of a header or footer story.
    fn story(&mut self, blocks: &[Block]) -> String {
        let saved = std::mem::take(&mut self.out);
        self.blocks(blocks, false);
        std::mem::replace(&mut self.out, saved)
    }

    fn blocks(&mut self, blocks: &[Block], top_level: bool) {
        let mut pending_after = 0.0;
        for (index, block) in blocks.iter().enumerate() {
            match block {
                Block::Paragraph(paragraph) => {
                    // Word keeps the larger of the gap above and below a
                    // paragraph boundary, it does not add them.
                    let before = paragraph.props.space_before.unwrap_or(0.0);
                    if index == 0 && !top_level {
                        // Word keeps a cell's first `w:before`; Typst drops
                        // weak space at the top of a container.
                        if before > 0.0 {
                            let _ = writeln!(self.out, "#v({})", pt(before));
                        }
                    } else {
                        self.spacing(f64::max(pending_after, before));
                    }
                    self.paragraph(paragraph);
                    pending_after = paragraph.props.space_after.unwrap_or(0.0);
                }
                Block::Table(table) => {
                    self.spacing(pending_after);
                    self.table(table);
                    pending_after = 0.0;
                }
                Block::PageBreak => {
                    if top_level {
                        self.out.push_str("#pagebreak()\n");
                    } else {
                        self.approximations.insert("page-break-in-cell");
                    }
                    pending_after = 0.0;
                }
            }
        }
    }

    fn spacing(&mut self, amount: f64) {
        if amount > 0.0 {
            let _ = writeln!(self.out, "#v({}, weak: true)", pt(amount));
        }
    }

    /// The font family and size that set a paragraph's line height.
    fn line_props<'p>(&self, paragraph: &'p Paragraph) -> &'p RunProps {
        paragraph
            .inlines
            .iter()
            .find_map(|inline| match inline {
                Inline::Text { props, .. } => Some(props),
                _ => None,
            })
            .unwrap_or(&paragraph.mark)
    }

    /// Word gives *every* line of a paragraph the full line pitch, a
    /// one-line paragraph included, so the pitch goes into the line box
    /// (`top-edge` above the baseline, `bottom-edge` below) with no leading,
    /// rather than into Typst's `leading`, which only exists between lines.
    /// Returns (above baseline, below baseline) in points.
    fn line_box(&self, paragraph: &Paragraph) -> (f64, f64) {
        let props = self.line_props(paragraph);
        let (family, _) = self.fonts.resolve(props.font.as_deref());
        let size = props.size_or_default();
        let metrics = self.fonts.line_metrics(&family);
        let natural = metrics.single() * size;
        let descent = metrics.descent * size;
        // Word seats the baseline `ascent + line gap` below the line top.
        let above = natural - descent;
        match paragraph.props.line.unwrap_or(LineSpacing::Auto(1.0)) {
            // A multiple above 1 adds its extra below the line; below 1 it
            // scales the whole box, ascent included.
            LineSpacing::Auto(factor) if factor < 1.0 => (above * factor, descent * factor),
            LineSpacing::Auto(factor) => (above, natural * factor - above),
            LineSpacing::AtLeast(line) => (above, natural.max(line) - above),
            // An exact line splits its extra above and below the natural
            // box; a shorter one keeps the descent and trims the top.
            LineSpacing::Exact(line) if line >= natural => {
                let extra = (line - natural) / 2.0;
                (above + extra, descent + extra)
            }
            LineSpacing::Exact(line) => (line - descent, descent),
        }
    }

    fn paragraph(&mut self, paragraph: &Paragraph) {
        let props = &paragraph.props;
        let left = props.indent_left.unwrap_or(0.0);
        let right = props.indent_right.unwrap_or(0.0);
        let first = props.first_line.unwrap_or(0.0);
        // A hanging indent pulls the first line out of the left indent.
        let (pad_left, first_line, hanging) = if first < 0.0 {
            (left + first, 0.0, -first)
        } else {
            (left, first, 0.0)
        };
        let (above, below) = self.line_box(paragraph);
        let align = props.align.unwrap_or_default();
        let anchors: String = paragraph
            .anchors
            .iter()
            .map(|a| anchor_code(a, &self.page))
            .collect();
        let _ = write!(
            self.out,
            "#block(width: 100%, sticky: {})[{}#pad(left: {}, right: {})[#set text(top-edge: {}, bottom-edge: -{}); #set par(leading: 0pt, justify: {}, first-line-indent: (amount: {}, all: true), hanging-indent: {}); #set align({}); #par[",
            props.keep_next == Some(true),
            anchors,
            pt(pad_left),
            pt(right),
            pt(above),
            pt(below),
            align == Align::Justify,
            pt(first_line),
            pt(hanging),
            match align {
                Align::Center => "center",
                Align::Right => "right",
                Align::Left | Align::Justify => "left",
            },
        );
        if let Some(label) = &paragraph.label {
            self.label(label, hanging);
        }
        if paragraph
            .inlines
            .iter()
            .all(|i| !matches!(i, Inline::Text { .. }))
        {
            // An empty paragraph still takes a line of its mark's size.
            let mark = paragraph.mark.clone();
            self.text_run("\u{200B}", &mark);
        }
        self.inlines(paragraph);
        // An explicit `par`: since Typst 0.13 lone inline content in a block is
        // not a paragraph, so indents set on `par` would not apply.
        self.out.push_str("]]]\n");
    }

    /// A paragraph's runs, tabs, breaks and footnotes.
    fn inlines(&mut self, paragraph: &Paragraph) {
        let mut tabs = paragraph.props.tabs.as_deref().unwrap_or(&[]).iter();
        for inline in &paragraph.inlines {
            match inline {
                Inline::Text { text, props } => self.text_run(text, props),
                Inline::Footnote(blocks) => self.footnote(blocks),
                Inline::Field { kind, props } => {
                    let (family, _) = self.fonts.resolve(props.font.as_deref());
                    let body = match kind {
                        FieldKind::Page => "#context counter(page).display()",
                        FieldKind::NumPages => "#context counter(page).final().first()",
                    };
                    self.styled(props, &family, body);
                }
                Inline::Image(image) => {
                    let _ = write!(self.out, "#box({})", image_call(image));
                }
                Inline::LineBreak => self.out.push_str("#linebreak()"),
                Inline::Tab => {
                    // Typst has no tab stops: right/center stops push the rest
                    // to the far side, other tabs advance a default stop.
                    match tabs.next().map(|t| t.kind) {
                        Some(TabKind::Right | TabKind::Center) => self.out.push_str("#h(1fr)"),
                        _ => {
                            self.approximations.insert("tab-stops");
                            let _ = write!(self.out, "#h({})", pt(DEFAULT_TAB));
                        }
                    }
                }
            }
        }
    }

    /// Typst places the note text at the page bottom and numbers it. Its
    /// paragraphs are written as runs only, so the number stays on the first
    /// line of the note (a block would push it onto a line of its own).
    fn footnote(&mut self, blocks: &[Block]) {
        self.out.push_str("#footnote[");
        let mut first = true;
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    if !first {
                        self.out.push_str("#linebreak()");
                    }
                    first = false;
                    self.inlines(paragraph);
                }
                Block::Table(_) | Block::PageBreak => {
                    self.approximations.insert("footnote-content");
                }
            }
        }
        self.out.push(']');
    }

    /// A list label at the start of the first line. With a tab suffix the
    /// text starts at the hanging indent when the label fits in it, else a
    /// little after the label (Word moves on to the next tab stop).
    fn label(&mut self, label: &Label, hanging: f64) {
        match label.suffix {
            LabelSuffix::Tab => {
                let stop = if hanging > 0.0 { hanging } else { DEFAULT_TAB };
                let _ = write!(self.out, "#context {{ let l = [");
                self.text_run(&label.text, &label.props);
                let _ = write!(
                    self.out,
                    "]; if measure(l).width < {stop} {{ box(width: {stop}, l) }} else {{ l + h({gap}) }} }}",
                    stop = pt(stop),
                    gap = pt(LABEL_GAP),
                );
            }
            LabelSuffix::Space => self.text_run(&format!("{} ", label.text), &label.props),
            LabelSuffix::Nothing => self.text_run(&label.text, &label.props),
        }
    }

    fn text_run(&mut self, text: &str, props: &RunProps) {
        let (family, substituted) = self.fonts.resolve(props.font.as_deref());
        if substituted && let Some(from) = &props.font {
            self.substitutions.insert(format!("{from} → {family}"));
        }
        let text = if props.caps == Some(true) {
            text.to_uppercase()
        } else {
            text.to_string()
        };
        let text = match self.cell_width {
            Some(width) if width > 0.0 => {
                let size = props.size_or_default();
                let bold = props.bold == Some(true);
                breakable_words(&text, |word| {
                    self.fonts
                        .advance(&family, bold, word)
                        .is_some_and(|em| em * size > width)
                })
            }
            _ => text,
        };
        self.styled(props, &family, &format!("#{}", string(&text)));
    }

    /// `body` (Typst markup) in the run's font, size, weight and decorations.
    fn styled(&mut self, props: &RunProps, family: &str, body: &str) {
        let mut open = 0;
        if props.underline == Some(true) {
            self.out.push_str("#underline[");
            open += 1;
        }
        if props.strike == Some(true) {
            self.out.push_str("#strike[");
            open += 1;
        }
        if let Some(fill) = &props.highlight {
            let _ = write!(self.out, "#highlight(fill: rgb(\"#{fill}\"))[");
            open += 1;
        }
        match props.vertical {
            Some(VerticalAlign::Superscript) => {
                self.out.push_str("#super[");
                open += 1;
            }
            Some(VerticalAlign::Subscript) => {
                self.out.push_str("#sub[");
                open += 1;
            }
            None => {}
        }
        let _ = write!(
            self.out,
            "#text(font: {}, size: {}",
            string(family),
            pt(props.size_or_default())
        );
        if props.bold == Some(true) {
            self.out.push_str(", weight: \"bold\"");
        }
        if props.italic == Some(true) {
            self.out.push_str(", style: \"italic\"");
        }
        if let Some(color) = &props.color {
            let _ = write!(self.out, ", fill: rgb(\"#{color}\")");
        }
        let _ = write!(self.out, ")[{body}]");
        for _ in 0..open {
            self.out.push(']');
        }
    }

    fn table(&mut self, table: &Table) {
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
fn breakable_words(text: &str, too_wide: impl Fn(&str) -> bool) -> String {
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

/// `image(...)` for a picture of the document at its Word size.
fn image_call(image: &Image) -> String {
    format!(
        "image({}, width: {}, height: {}, fit: \"stretch\")",
        string(&image.path),
        pt(image.width.max(MIN_IMAGE_SIZE)),
        pt(image.height.max(MIN_IMAGE_SIZE)),
    )
}

/// Typst draws nothing for a zero size; Word still shows a hairline.
const MIN_IMAGE_SIZE: f64 = 0.5;

/// A floating picture, placed from the top-left of its paragraph's block
/// (column and paragraph) or, through `here()`, from the page or margin.
fn anchor_code(anchor: &Anchor, page: &PageSetup) -> String {
    let (width, height) = anchor.content.size();
    let image = match &anchor.content {
        Floating::Image(image) => image_call(image),
        Floating::Line(line) => {
            let (from, to) = if line.rising {
                (
                    format!("(0pt, {})", pt(line.height)),
                    format!("({}, 0pt)", pt(line.width)),
                )
            } else {
                (
                    "(0pt, 0pt)".to_string(),
                    format!("({}, {})", pt(line.width), pt(line.height)),
                )
            };
            format!(
                "line(start: {from}, end: {to}, stroke: {} + rgb(\"#{}\"))",
                pt(line.stroke),
                line.color
            )
        }
    };
    let text_width = page.width - page.margin_left - page.margin_right;
    let text_height = page.height - page.margin_top - page.margin_bottom;
    // Absolute (page) coordinate of an axis, or `None` when it is relative
    // to the paragraph block.
    let absolute = |from: PositionFrom, place: Placement, start: f64, span: f64, size: f64| {
        let origin = match from {
            PositionFrom::Page => 0.0,
            PositionFrom::Margin => start,
            PositionFrom::Text => return None,
        };
        let span = if from == PositionFrom::Page {
            span + 2.0 * start
        } else {
            span
        };
        Some(match place {
            Placement::Offset(offset) => origin + offset,
            Placement::Start => origin,
            Placement::Center => origin + (span - size) / 2.0,
            Placement::End => origin + span - size,
        })
    };
    let x = absolute(
        anchor.horizontal.from,
        anchor.horizontal.place,
        page.margin_left,
        text_width,
        width,
    );
    let y = absolute(
        anchor.vertical.from,
        anchor.vertical.place,
        page.margin_top,
        text_height,
        height,
    );
    let relative = |place: Placement| match place {
        Placement::Offset(offset) => pt(offset),
        _ => "0pt".to_string(),
    };
    let align = match anchor.horizontal.place {
        _ if x.is_some() => "left",
        Placement::Center => "center",
        Placement::End => "right",
        Placement::Start | Placement::Offset(_) => "left",
    };
    let dx = x.map_or_else(
        || relative(anchor.horizontal.place),
        |x| format!("{} - here().position().x", pt(x)),
    );
    let dy = y.map_or_else(
        || relative(anchor.vertical.place),
        |y| format!("{} - here().position().y", pt(y)),
    );
    let prefix = if x.is_some() || y.is_some() {
        "#context "
    } else {
        "#"
    };
    format!("{prefix}place(top + {align}, dx: {dx}, dy: {dy}, {image})")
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

/// Word's default tab stop interval (0.5").
const DEFAULT_TAB: f64 = 36.0;

/// Space after a label wider than its hanging indent.
const LABEL_GAP: f64 = 6.0;

/// A single Word border (`sz` 4 = half a point).
const LINE: &str = "0.5pt + black";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_escape_only_backslash_and_quote() {
        assert_eq!(
            string(r#"a "b" \ #c *d* $e$ [f] <g> @h"#),
            r#""a \"b\" \\ #c *d* $e$ [f] <g> @h""#
        );
        assert_eq!(string("x\u{0}y\nz"), "\"xy z\"");
    }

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

    #[test]
    fn lengths_are_short() {
        assert_eq!(pt(12.0), "12pt");
        assert_eq!(pt(12.345), "12.35pt");
        assert_eq!(pt(-3.5), "-3.5pt");
    }
}
