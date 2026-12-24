//! DocModel → Typst source. User text always goes in as code-mode strings
//! (`#"…"`), so only `\` and `"` need escaping (docs/en/notes/office2pdf.md §5). Paragraph and
//! block spacing are switched off and Word's gaps emitted as explicit `#v`:
//! at each boundary the larger of the `w:after` above and `w:before` below.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::fonts::FontSet;
use crate::markup::{pt, rgb_hex, string_on_one_line};
use crate::slides::Files;

mod columns;
mod decoration;
mod fit;
mod frames;
mod page;
mod shapes;
mod table;
mod tabs;
mod wrap;

use crate::model::{
    Align, Block, Document, FieldKind, Inline, Label, LabelSuffix, LineSpacing, PageSetup,
    Paragraph, RunProps, SectionStart, VerticalAlign,
};
use decoration::Frame;
use page::{image_call, place_code};
use table::{LINE_SEPARATOR, breakable_words};

pub use columns::{OVERFLOW_LABEL, UNBALANCED_LABEL};
pub use fit::fit_stories;

pub struct Generated {
    pub source: String,
    /// Pictures the shapes use, by virtual path (the document's own are in
    /// `Document::files`).
    pub files: Files,
    /// Word fonts that were replaced by another family (`from → to`).
    pub substitutions: BTreeSet<String>,
    /// Things rendered only approximately (e.g. tab stops).
    pub approximations: BTreeSet<&'static str>,
    /// Features found while writing that this backend draws wrongly (such
    /// as text wrapping it cannot lay out); strict mode refuses them.
    pub unsupported: BTreeSet<&'static str>,
}

pub fn generate(document: &Document, fonts: &FontSet) -> Generated {
    let mut generator = Generator::new(document.sections[0].page, fonts);
    let blocks: usize = document.sections.iter().map(|s| s.blocks.len()).sum();
    generator.out.reserve(4096 + blocks * 256);
    generator.preamble(&document.separator);
    let preamble_end = generator.out.len();
    for (index, section) in document.sections.iter().enumerate() {
        let columns = &section.columns;
        // Word balances the columns before a continuous break.
        let next = document.sections.get(index + 1);
        let balance =
            columns.count > 1 && next.is_some_and(|n| n.start == SectionStart::Continuous);
        let page = &section.page;
        let count = columns.count.max(1) as f64;
        generator.column_width =
            (page.width - page.margin_left - page.margin_right - columns.gap * (count - 1.0))
                / count;
        let wrap = generator.section(index, section, document.sections[..index].last());
        let separator = (columns.count > 1 && columns.separator)
            .then(|| generator.separator_start(index, columns));
        if !columns.unequal.is_empty() {
            generator.unequal_columns(index, section);
            if let Some(separator) = separator {
                generator.separator_end(separator);
            }
            continue;
        }
        // Only a columns block of its own can be balanced, and not when the
        // author placed column breaks.
        let balanced = balance && wrap && !section.blocks.contains(&Block::ColumnBreak);
        if balance && !balanced {
            generator.approximations.insert("column-balance");
        }
        if balanced {
            generator.balanced_columns_start(columns);
            generator.in_columns = true;
        } else if wrap {
            let _ = writeln!(
                generator.out,
                "#columns({}, gutter: {})[",
                columns.count,
                pt(columns.gap)
            );
            generator.in_columns = true;
        }
        generator.blocks(&section.blocks, true);
        if wrap {
            generator.out.push_str("]\n");
            generator.in_columns = false;
        }
        if let Some(separator) = separator {
            generator.separator_end(separator);
        }
    }
    let background = generator.separators_background();
    generator.out.insert_str(preamble_end, &background);
    if !document.endnotes.is_empty() {
        // Word's endnote separator: a 2" rule on a line of its own.
        generator
            .out
            .push_str("#v(6pt)\n#line(length: 144pt, stroke: 0.5pt)\n#v(6pt)\n");
        generator.page_top = None;
        generator.blocks(&document.endnotes, true);
    }
    Generated {
        source: generator.out,
        files: generator.files,
        substitutions: generator.substitutions,
        approximations: generator.approximations,
        unsupported: generator.unsupported,
    }
}

struct Generator<'a> {
    fonts: &'a FontSet,
    out: String,
    substitutions: BTreeSet<String>,
    approximations: BTreeSet<&'static str>,
    unsupported: BTreeSet<&'static str>,
    /// Text width of the table cell being written, in points.
    cell_width: Option<f64>,
    page: PageSetup,
    /// Width of the section's text column, in points.
    column_width: f64,
    /// Replaces a paragraph's text (labels stay): set for one `paragraph`.
    body: Option<String>,
    /// Columns set on the page (`set page(columns:)`).
    page_columns: usize,
    /// Inside a `columns` block (a continuous section with its own columns).
    in_columns: bool,
    /// Writing a header or footer.
    in_story: bool,
    /// Where the text of the section being written starts on its first
    /// page, from the page top; `None` when the section starts no page.
    page_top: Option<f64>,
    /// Top and bottom of the page body, from the page top, in points.
    body_top: f64,
    body_bottom: f64,
    /// Lines between columns, drawn on the page background.
    separators: Vec<columns::Separator>,
    /// `bloomcast-balance` has been defined.
    balance_helper: bool,
    /// Pictures the shapes drawn so far use, and how many shapes that is.
    files: Files,
    shapes: usize,
}

impl<'a> Generator<'a> {
    fn new(page: PageSetup, fonts: &'a FontSet) -> Self {
        Self {
            fonts,
            out: String::new(),
            substitutions: BTreeSet::new(),
            approximations: BTreeSet::new(),
            unsupported: BTreeSet::new(),
            cell_width: None,
            page,
            column_width: 0.0,
            body: None,
            page_columns: 1,
            in_columns: false,
            in_story: false,
            page_top: None,
            body_top: 0.0,
            body_bottom: 0.0,
            separators: Vec::new(),
            balance_helper: false,
            files: Files::new(),
            shapes: 0,
        }
    }

    /// Width of the text being written: the table cell's or the column's.
    fn text_width(&self) -> f64 {
        self.cell_width.unwrap_or(self.column_width)
    }

    fn preamble(&mut self, separator: &Paragraph) {
        let (default_font, _) = self.fonts.resolve(None);
        let _ = writeln!(
            self.out,
            "#set text(font: {}, size: 10pt, lang: \"vi\", hyphenate: false, top-edge: \"ascender\", bottom-edge: \"descender\")",
            string_on_one_line(&default_font)
        );
        // Word's separator is a 2" rule in a paragraph of its own between
        // the text and the notes.
        let (above, below) = self.line_box(separator);
        // Word breaks lines one at a time, filling each before the next;
        // Typst would weigh a justified paragraph's breaks all together.
        let _ = writeln!(
            self.out,
            "#set par(spacing: 0pt, leading: 0pt, justify: false, linebreaks: \"simple\")\n#set block(spacing: 0pt)\n\
             #set footnote.entry(separator: line(length: 144pt, stroke: 0.5pt), clearance: {}, gap: 0pt, indent: 0pt)",
            pt(above + below),
        );
        self.out.push_str(tabs::HELPERS);
        self.out.push_str(wrap::HELPERS);
    }

    fn blocks(&mut self, blocks: &[Block], top_level: bool) {
        let mut pending_after = 0.0;
        // The gap above was painted inside the previous paragraph.
        let mut gap_painted = false;
        // Blocks already written beside a wrapped picture.
        let mut skip_to = 0;
        for (index, block) in blocks.iter().enumerate() {
            if index < skip_to {
                continue;
            }
            match block {
                Block::Paragraph(paragraph) => {
                    // Word keeps the larger of the gap above and below a
                    // paragraph boundary, it does not add them.
                    let before = paragraph.props.space_before.unwrap_or(0.0);
                    if gap_painted {
                        // Already inside the previous paragraph's frame.
                    } else if index == 0 && !top_level {
                        // Word keeps a cell's first `w:before`; Typst drops
                        // weak space at the top of a container.
                        if before > 0.0 {
                            let _ = writeln!(self.out, "#v({})", pt(before));
                        }
                    } else {
                        self.spacing(f64::max(pending_after, before));
                    }
                    let previous = index.checked_sub(1).and_then(|i| blocks.get(i));
                    let next = blocks.get(index + 1);
                    let next = match next {
                        Some(Block::Paragraph(next)) => Some(next),
                        _ => None,
                    };
                    let mut frame = Frame {
                        joins_previous: matches!(previous, Some(Block::Paragraph(p)) if decoration::joined(p, paragraph)),
                        joins_next: next.is_some_and(|n| decoration::joined(paragraph, n)),
                        gap_below: 0.0,
                    };
                    let after = paragraph.props.space_after.unwrap_or(0.0);
                    gap_painted = frame.joins_next && decoration::paints_gap(&paragraph.props);
                    if let (true, Some(next)) = (gap_painted, next) {
                        frame.gap_below = after.max(next.props.space_before.unwrap_or(0.0));
                    }
                    if let Some(which) = self.wrap_anchor(paragraph).filter(|_| top_level) {
                        let (count, after) = self.wrapped(blocks, index, which);
                        skip_to = index + count;
                        gap_painted = false;
                        pending_after = after;
                        continue;
                    }
                    self.paragraph(paragraph, frame);
                    pending_after = if gap_painted { 0.0 } else { after };
                }
                Block::Frame(frame) => {
                    gap_painted = false;
                    let mut taken = frames::Taken::default();
                    let page_top = match index.checked_sub(1).map(|i| &blocks[i]) {
                        _ if !top_level || self.in_columns => None,
                        None => self.page_top,
                        Some(Block::PageBreak) => Some(self.body_top),
                        Some(_) => None,
                    };
                    let code = self.capture(|g| {
                        taken = g.frame(frame, &blocks[index + 1..], top_level, page_top);
                    });
                    if taken.in_flow {
                        self.spacing(pending_after);
                        pending_after = 0.0;
                    } else if taken.beside > 0 {
                        // The paragraphs beside it keep their gap above.
                        if let Some(Block::Paragraph(next)) = blocks.get(index + 1) {
                            let before = next.props.space_before.unwrap_or(0.0);
                            self.spacing(pending_after.max(before));
                        }
                        skip_to = index + 1 + taken.beside;
                        pending_after = taken.after;
                    }
                    self.out.push_str(&code);
                }
                Block::Table(table) => {
                    gap_painted = false;
                    self.spacing(pending_after);
                    self.table(table);
                    pending_after = 0.0;
                }
                Block::ColumnBreak => {
                    gap_painted = false;
                    if top_level {
                        // Without columns Typst moves to the next page, as Word does.
                        self.out.push_str("#colbreak()\n");
                    } else {
                        self.approximations.insert("column-break-in-cell");
                    }
                    pending_after = 0.0;
                }
                Block::PageBreak if self.in_columns => {
                    // Typst allows no page break inside a `columns` block.
                    gap_painted = false;
                    self.approximations.insert("page-break-in-columns");
                    self.out.push_str("#colbreak()\n");
                    pending_after = 0.0;
                }
                Block::PageBreak => {
                    gap_painted = false;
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
    /// Without text, the larger of the mark and the paragraph's runs
    /// (empty ones, or ones holding only a floating picture).
    fn line_props<'p>(&self, paragraph: &'p Paragraph) -> &'p RunProps {
        let text = paragraph.inlines.iter().find_map(|inline| match inline {
            Inline::Text { props, .. } => Some(props),
            _ => None,
        });
        text.unwrap_or_else(|| match &paragraph.tallest_run {
            Some(run) if run.size_or_default() > paragraph.mark.size_or_default() => run,
            _ => &paragraph.mark,
        })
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

    /// From one baseline of the paragraph to the next, in points.
    fn line_pitch(&self, paragraph: &Paragraph) -> f64 {
        let (above, below) = self.line_box(paragraph);
        above + below
    }

    fn paragraph(&mut self, paragraph: &Paragraph, frame: Frame) {
        let props = &paragraph.props;
        let left = props.indent_left.unwrap_or(0.0);
        let right = props.indent_right.unwrap_or(0.0);
        let first = props.first_line.unwrap_or(0.0);
        // A hanging indent pulls the first line out of the left indent.
        let (pad_left, mut first_line, hanging) = if first < 0.0 {
            (left + first, 0.0, -first)
        } else {
            (left, first, 0.0)
        };
        let (above, below) = self.line_box(paragraph);
        let align = props.align.unwrap_or_default();
        // Typst applies `first-line-indent` to start-aligned text only. Word
        // centres (or right-aligns) the first line in what is left after the
        // indent: the same as a fixed space at its start, centred with it.
        let lead = if matches!(align, Align::Center | Align::Right) && first_line > 0.0 {
            std::mem::replace(&mut first_line, 0.0)
        } else {
            0.0
        };
        if paragraph.anchors.iter().any(|a| a.wrap.is_some()) {
            // Drawn over the text, which does not make way for it.
            self.unsupported.insert("text-wrap");
        }
        let mut anchors = String::new();
        for anchor in &paragraph.anchors {
            let body = self.floating(&anchor.content);
            let size = anchor.content.size();
            let placed = place_code(anchor.horizontal, anchor.vertical, size, &body, &self.page);
            anchors.push_str(&placed);
        }
        let mut double = false;
        let decoration = decoration::block_args(props, frame, &mut double);
        if double {
            self.approximations.insert("double-borders");
        }
        let _ = write!(
            self.out,
            "#block(width: 100%, sticky: {}, breakable: {})[{}#pad(left: {}, right: {})[{}#set text(top-edge: {}, bottom-edge: -{}{}); #set par(leading: 0pt, justify: {}, first-line-indent: (amount: {}, all: true), hanging-indent: {}); #set align({}); #par[",
            props.keep_next == Some(true),
            props.keep_lines != Some(true),
            anchors,
            pt(pad_left),
            pt(right),
            if decoration.is_empty() {
                String::new()
            } else {
                format!("#block(width: 100%{decoration})[")
            },
            pt(above),
            pt(below),
            // Typst avoids lone lines, as Word does unless widow control is
            // turned off.
            if props.widow_control != Some(false) {
                ""
            } else {
                ", costs: (widow: 0%, orphan: 0%)"
            },
            align == Align::Justify,
            pt(first_line),
            pt(hanging),
            match align {
                Align::Center => "center",
                Align::Right => "right",
                Align::Left | Align::Justify => "left",
            },
        );
        if lead > 0.0 {
            let _ = write!(self.out, "#h({})", pt(lead));
        }
        if let Some(label) = &paragraph.label {
            self.label(label, hanging);
        }
        if let Some(body) = self.body.take() {
            self.out.push_str(&body);
        } else {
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
        }
        // An explicit `par`: since Typst 0.13 lone inline content in a block is
        // not a paragraph, so indents set on `par` would not apply.
        self.out.push_str(if decoration.is_empty() {
            "]]]\n"
        } else {
            "]]]]\n"
        });
    }

    /// A paragraph's runs, tabs, breaks and footnotes.
    fn inlines(&mut self, paragraph: &Paragraph) {
        if paragraph
            .inlines
            .iter()
            .any(|i| matches!(i, Inline::Tab(_)))
        {
            self.tabbed_inlines(paragraph);
            return;
        }
        // Word lets spaces at the end of a line hang past the margin; Typst
        // counts those at the end of a paragraph and wraps the line early.
        let last = paragraph.inlines.len().saturating_sub(1);
        for (index, inline) in paragraph.inlines.iter().enumerate() {
            match inline {
                Inline::Text { text, props } if index == last && props.underline != Some(true) => {
                    self.text_run(text.trim_end_matches(' '), props)
                }
                _ => self.inline(inline),
            }
        }
    }

    /// One run, field, picture, footnote or line break (tabs are laid out
    /// by `tabbed_inlines`; one reaching here is a plain gap).
    fn inline(&mut self, inline: &Inline) {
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
                let _ = write!(self.out, "#box({})", image_call(image, self.fonts));
            }
            Inline::Shape(shape) => {
                let markup = self.shape_call(shape);
                let _ = write!(self.out, "#box({markup})");
            }
            Inline::Rule(rule) => self.out.push_str(&shapes::rule_call(rule)),
            Inline::LineBreak => self.out.push_str("#linebreak()"),
            Inline::Tab(_) => {
                let _ = write!(self.out, "#h({})", pt(self.page.default_tab));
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
                    // Word's line pitch, as in body paragraphs.
                    let (above, below) = self.line_box(paragraph);
                    let _ = write!(
                        self.out,
                        "#[#set text(top-edge: {}, bottom-edge: -{});",
                        pt(above),
                        pt(below)
                    );
                    self.inlines(paragraph);
                    self.out.push(']');
                }
                Block::Table(_) | Block::PageBreak | Block::ColumnBreak | Block::Frame(_) => {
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
                let stop = if hanging > 0.0 {
                    hanging
                } else {
                    self.page.default_tab
                };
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
        // Word breaks a word wider than the line at the line's edge; Typst
        // would let it run off the page.
        let text = match self.cell_width.or(Some(self.column_width)) {
            Some(width) if width > 0.0 => {
                let size = props.size_or_default();
                let bold = props.bold == Some(true);
                breakable_words(&text, |word| {
                    self.fonts
                        .advance(&family, bold, word)
                        .is_none_or(|em| em * size <= width)
                })
            }
            _ => text,
        };
        self.styled(props, &family, &slashed_words_kept(&text));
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
            let _ = write!(self.out, "#highlight(fill: {})[", rgb_hex(fill));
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
            string_on_one_line(family),
            pt(props.size_or_default())
        );
        if props.bold == Some(true) {
            self.out.push_str(", weight: \"bold\"");
        }
        if props.italic == Some(true) {
            self.out.push_str(", style: \"italic\"");
        }
        if let Some(color) = &props.color {
            let _ = write!(self.out, ", fill: {}", rgb_hex(color));
        }
        let _ = write!(self.out, ")[{body}]");
        for _ in 0..open {
            self.out.push(']');
        }
    }
}

/// Space after a label wider than its hanging indent.
const LABEL_GAP: f64 = 6.0;

/// `text` as Typst code, a word with a slash inside (`a/b`) boxed whole:
/// Word keeps it on one line, where Unicode (and Typst) may break after the
/// slash. A box keeps the text as it is for copying and searching, unlike a
/// joiner character. A word too wide for its line was already cut at its
/// slashes by a line separator, so such pieces are left free.
fn slashed_words_kept(text: &str) -> String {
    let inner_slash =
        |word: &str| word.trim_end_matches('/').contains('/') && !word.contains(LINE_SEPARATOR);
    if !text.split_whitespace().any(inner_slash) {
        return format!("#{}", string_on_one_line(text));
    }
    let mut out = String::new();
    let mut plain = String::new();
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        if inner_slash(word) {
            if !plain.is_empty() {
                let _ = write!(out, "#{}", string_on_one_line(&plain));
                plain.clear();
            }
            let _ = write!(out, "#box[#{}]", string_on_one_line(word));
            plain.push_str(&piece[word.len()..]);
        } else {
            plain.push_str(piece);
        }
    }
    if !plain.is_empty() {
        let _ = write!(out, "#{}", string_on_one_line(&plain));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_escape_only_backslash_and_quote() {
        assert_eq!(
            string_on_one_line(r#"a "b" \ #c *d* $e$ [f] <g> @h"#),
            r#""a \"b\" \\ #c *d* $e$ [f] <g> @h""#
        );
        assert_eq!(string_on_one_line("x\u{0}y\nz"), "\"xy z\"");
    }

    #[test]
    fn lengths_are_short() {
        assert_eq!(pt(12.0), "12pt");
        assert_eq!(pt(12.345), "12.35pt");
        assert_eq!(pt(-3.5), "-3.5pt");
    }
}
