//! DocModel → Typst source. User text always goes in as code-mode strings
//! (`#"…"`), so only `\` and `"` need escaping (docs/13 §5). Word spacing is
//! additive (after + before), so paragraph and block spacing are switched off
//! and emitted as explicit `#v`.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::fonts::FontSet;
use crate::model::{
    Align, Block, Cell, CellAlign, Document, Inline, LineSpacing, Paragraph, RunProps, TabKind,
    Table, TableBorders, VerticalAlign,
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
        let _ = writeln!(
            self.out,
            "#set text(font: {}, size: 10pt, lang: \"vi\", hyphenate: false, top-edge: \"ascender\", bottom-edge: \"descender\")",
            string(&default_font)
        );
        self.out.push_str(
            "#set par(spacing: 0pt, leading: 0pt, justify: false)\n#set block(spacing: 0pt)\n",
        );
    }

    fn blocks(&mut self, blocks: &[Block], top_level: bool) {
        let mut pending_after = 0.0;
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => {
                    let before = paragraph.props.space_before.unwrap_or(0.0);
                    self.spacing(pending_after + before);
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
        match paragraph.props.line.unwrap_or(LineSpacing::Auto(1.0)) {
            // Extra space of a multiple/at-least line goes above the text.
            LineSpacing::Auto(factor) => {
                let pitch = natural * factor;
                (pitch - descent, descent)
            }
            LineSpacing::AtLeast(line) => {
                let pitch = natural.max(line);
                (pitch - descent, descent)
            }
            // Word seats the baseline four fifths down an exact line.
            LineSpacing::Exact(line) => (line * 0.8, line * 0.2),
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
        let _ = write!(
            self.out,
            "#block(width: 100%, sticky: {})[#pad(left: {}, right: {})[#set text(top-edge: {}, bottom-edge: -{}); #set par(leading: 0pt, justify: {}, first-line-indent: (amount: {}, all: true), hanging-indent: {}); #set align({}); ",
            props.keep_next == Some(true),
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
        if paragraph
            .inlines
            .iter()
            .all(|i| !matches!(i, Inline::Text { .. }))
        {
            // An empty paragraph still takes a line of its mark's size.
            let mark = paragraph.mark.clone();
            self.text_run("\u{200B}", &mark);
        }
        let mut tabs = props.tabs.as_deref().unwrap_or(&[]).iter();
        for inline in &paragraph.inlines {
            match inline {
                Inline::Text { text, props } => self.text_run(text, props),
                Inline::LineBreak => self.out.push_str("#linebreak()"),
                Inline::Tab => {
                    // Typst has no tab stops: right/center stops push the rest
                    // to the far side, other tabs advance a default stop.
                    match tabs.next().map(|t| t.kind) {
                        Some(TabKind::Right | TabKind::Center) => self.out.push_str("#h(1fr)"),
                        _ => {
                            self.approximations.insert("tab-stops");
                            self.out.push_str("#h(36pt)");
                        }
                    }
                }
            }
        }
        self.out.push_str("]]\n");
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
            string(&family),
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
        let _ = write!(self.out, ")[#{}]", string(&text));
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
                self.cell(cell, cell_stroke(&table.borders, cell, edges));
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
    fn strings_escape_only_backslash_and_quote() {
        assert_eq!(
            string(r#"a "b" \ #c *d* $e$ [f] <g> @h"#),
            r#""a \"b\" \\ #c *d* $e$ [f] <g> @h""#
        );
        assert_eq!(string("x\u{0}y\nz"), "\"xy z\"");
    }

    #[test]
    fn lengths_are_short() {
        assert_eq!(pt(12.0), "12pt");
        assert_eq!(pt(12.345), "12.35pt");
        assert_eq!(pt(-3.5), "-3.5pt");
    }
}
