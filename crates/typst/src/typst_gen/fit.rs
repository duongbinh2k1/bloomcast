//! Headers and footers measured before the document is laid out.
//!
//! Word moves the text clear of a header or footer taller than its margin,
//! but Typst's margins are set before what they hold is laid out. A story
//! that may not fit its margin is measured first, each on a page of a
//! measuring document as tall as it is, and so is what one places on the
//! page (`w:framePr`, `w:tblpPr`), which must stay out of the text. Most
//! stories are a line or two that surely fit, and are not measured.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use super::Generator;
use crate::Error;
use crate::fonts::FontSet;
use crate::markup::pt;
use crate::model::{Block, Document, FrameWrap, Inline, Paragraph, PositionFrom, Story, Table};

/// Width of a digit in ems, and the digits a page number may have.
const DIGIT: f64 = 0.6;
const PAGE_DIGITS: f64 = 5.0;

/// Measures the headers and footers of `document` that may be taller than
/// their margins, and what they place on the page.
pub fn fit_stories(document: &mut Document, fonts: &Arc<FontSet>) -> Result<(), Error> {
    let mut generator = Generator::new(document.sections[0].page, fonts);
    let mut pages = Pages::default();
    let mut stories: Vec<(usize, &mut Option<f64>)> = Vec::new();
    let mut frames: Vec<(usize, &mut Option<(f64, bool)>)> = Vec::new();
    for section in &mut document.sections {
        let page = section.page;
        generator.page = page;
        generator.column_width = page.width - page.margin_left - page.margin_right;
        let header_room = page.margin_top - page.header_distance;
        let footer_room = page.margin_bottom - page.footer_distance;
        let headers = section.headers.shown_mut(&page).map(|s| (s, header_room));
        let footers = section.footers.shown_mut(&page).map(|s| (s, footer_room));
        for (Story { blocks, height }, room) in headers.chain(footers) {
            let width = generator.column_width;
            if generator
                .most_height(blocks, width)
                .is_none_or(|most| most > room)
            {
                let mut story = generator.story(blocks);
                if let Some(Block::Paragraph(last)) = blocks.last() {
                    let after = last.props.space_after.unwrap_or(0.0);
                    let _ = write!(story, "#v({})", pt(after));
                }
                stories.push((pages.add(width, &format!("[{story}]")), height));
            }
            for block in blocks {
                if let Block::Frame(frame) = block
                    && frame.vertical.from != PositionFrom::Text
                    && frame.wrap == FrameWrap::Around
                    && frame.height.is_none()
                {
                    let body = generator.frame_body(frame);
                    let index = pages.add(frame.width.unwrap_or(width), &body);
                    frames.push((index, &mut frame.height));
                }
            }
        }
    }
    if pages.source.is_empty() {
        return Ok(());
    }
    let mut source = String::new();
    std::mem::swap(&mut source, &mut generator.out);
    generator.preamble(&document.separator);
    source.insert_str(0, &generator.out);
    source.push_str("#set page(width: auto, height: auto, margin: 0pt)\n");
    source.push_str(&pages.source);
    generator.files.extend(document.files.clone());
    let paged = crate::typeset(&source, fonts, &generator.files)?;
    let heights: Vec<f64> = paged
        .pages()
        .iter()
        .map(|page| page.frame.height().to_pt())
        .collect();
    if heights.len() != pages.count {
        return Err(Error::Typeset(format!(
            "measuring {} headers and footers gave {} pages",
            pages.count,
            heights.len()
        )));
    }
    for (index, height) in stories {
        *height = Some(heights[index]);
    }
    for (index, height) in frames {
        *height = Some((heights[index], false));
    }
    Ok(())
}

/// The pages of the measuring document. Sections mostly share their
/// headers and footers: the same content is measured once.
#[derive(Default)]
struct Pages {
    source: String,
    count: usize,
    known: HashMap<String, usize>,
}

impl Pages {
    /// The page `body` (code mode) is measured on, `width` points wide.
    fn add(&mut self, width: f64, body: &str) -> usize {
        let page = format!("#block(width: {}, {body})\n", pt(width));
        if let Some(index) = self.known.get(&page) {
            return *index;
        }
        if self.count > 0 {
            self.source.push_str("#pagebreak()\n");
        }
        let _ = self.source.write_str(&page);
        self.known.insert(page, self.count);
        self.count += 1;
        self.count - 1
    }
}

impl Generator<'_> {
    /// A height `blocks` surely do not pass in a column of `width`, `None`
    /// when only layout can tell.
    fn most_height(&self, blocks: &[Block], width: f64) -> Option<f64> {
        blocks.iter().try_fold(0.0, |height, block| {
            let own = match block {
                Block::Paragraph(paragraph) => self.most_paragraph_height(paragraph, width)?,
                Block::Table(table) => self.most_table_height(table)?,
                // Placed on the page, not in the text.
                Block::Frame(frame) if frame.vertical.from != PositionFrom::Text => 0.0,
                Block::Frame(_) | Block::PageBreak | Block::ColumnBreak => return None,
            };
            Some(height + own)
        })
    }

    fn most_paragraph_height(&self, paragraph: &Paragraph, width: f64) -> Option<f64> {
        let props = &paragraph.props;
        let indents = [props.indent_left, props.indent_right, props.first_line]
            .into_iter()
            .map(|indent| indent.unwrap_or(0.0).abs())
            .sum::<f64>();
        let width = width - indents;
        if width <= 0.0
            || paragraph.label.is_some()
            || props.borders.as_ref().is_some_and(|b| !b.is_empty())
        {
            return None;
        }
        let mut text = 0.0;
        let mut lines = 1.0;
        let (mut pictures, mut tallest) = (0.0, 0.0);
        let mut picture = |width: f64, height: f64| {
            pictures += height;
            tallest = f64::max(tallest, height);
            width
        };
        for inline in &paragraph.inlines {
            match inline {
                Inline::Text { text: run, props } => {
                    let (family, _) = self.fonts.resolve(props.font.as_deref());
                    let bold = props.bold == Some(true);
                    let run = if props.caps == Some(true) {
                        run.to_uppercase()
                    } else {
                        run.clone()
                    };
                    text += self.fonts.advance(&family, bold, &run)? * props.size_or_default();
                }
                Inline::Field { props, .. } => {
                    text += PAGE_DIGITS * DIGIT * props.size_or_default();
                }
                Inline::Tab(_) | Inline::LineBreak => lines += 1.0,
                Inline::Image(image) => text += picture(image.width, image.height),
                Inline::Shape(shape) => text += picture(shape.width, shape.height),
                Inline::Rule(_) | Inline::Footnote(_) => return None,
            }
        }
        // Any two lines in a row hold more than one line's width of text.
        if text > width {
            lines += (2.0 * text / width).ceil();
        }
        let content = if lines == 1.0 {
            // Pictures stand on the line's baseline.
            let (above, below) = self.line_box(paragraph);
            above.max(tallest) + below
        } else {
            lines * self.line_pitch(paragraph) + pictures
        };
        Some(content + props.space_before.unwrap_or(0.0) + props.space_after.unwrap_or(0.0))
    }

    fn most_table_height(&self, table: &Table) -> Option<f64> {
        table.rows.iter().try_fold(0.0, |height, row| {
            let mut tallest = row.min_height.unwrap_or(0.0);
            for cell in &row.cells {
                let text = self.most_height(&cell.blocks, table.text_width(cell))?;
                tallest = f64::max(tallest, cell.margins.top + text + cell.margins.bottom);
            }
            Some(height + tallest + super::table::BORDER * 2.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use typst::layout::{Frame, FrameItem};

    use super::*;

    fn fonts() -> Arc<FontSet> {
        Arc::new(FontSet::from_data(
            typst_assets::fonts().map(|data| data.to_vec()),
        ))
    }

    #[test]
    fn a_header_that_surely_fits_is_not_measured() {
        for case in ["invoice-basic", "images"] {
            let docx = std::fs::read(format!(
                "{}/../../fixtures/{case}/expected.docx",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let mut document = crate::parse::read(&docx).unwrap();
            fit_stories(&mut document, &fonts()).unwrap();
            for section in &document.sections {
                for story in [&section.headers.default, &section.footers.default] {
                    let height = story.as_ref().and_then(|s| s.height);
                    assert_eq!(height, None, "{case}: {story:?}");
                }
            }
        }
    }

    /// Where the text of `frame` starts, from the top of the page.
    fn baselines(frame: &Frame, top: f64, found: &mut Vec<f64>) {
        for (at, item) in frame.items() {
            let y = top + at.y.to_pt();
            match item {
                FrameItem::Group(group) => baselines(&group.frame, y, found),
                FrameItem::Text(_) => found.push(y),
                _ => {}
            }
        }
    }

    #[test]
    fn a_tall_first_page_footer_stays_on_its_page() {
        let docx = std::fs::read(format!(
            "{}/../../fixtures/invoice-basic/expected.docx",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let mut document = crate::parse::read(&docx).unwrap();
        let section = &mut document.sections[0];
        section.page.title_page = true;
        // Ten lines on the first page, one on the others.
        let line = section.footers.default.clone().unwrap().blocks;
        section.blocks = std::iter::repeat_n(line[0].clone(), 100).collect();
        section.footers.first = Some(Story {
            blocks: std::iter::repeat_n(line[0].clone(), 10).collect(),
            height: None,
        });
        section.headers.first = section.footers.first.clone();
        let height = section.page.height;
        let fonts = fonts();
        fit_stories(&mut document, &fonts).unwrap();
        let source = crate::typst_gen::generate(&document, &fonts).source;
        let paged = crate::typeset(&source, &fonts, &document.files).unwrap();
        let mut lines = Vec::new();
        baselines(&paged.pages()[0].frame, 0.0, &mut lines);
        lines.sort_by(f64::total_cmp);
        lines.dedup_by(|a, b| (*a - *b).abs() < 0.1);
        assert!(
            lines[0] > 0.0 && *lines.last().unwrap() < height,
            "{lines:?}"
        );
        // No two lines on top of each other.
        let closest = lines
            .windows(2)
            .map(|l| l[1] - l[0])
            .fold(f64::MAX, f64::min);
        assert!(closest > 8.0, "{closest}: {lines:?}");
        assert!(lines.len() > 30, "{lines:?}");
    }
}
