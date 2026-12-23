//! Page furniture: header and footer stories, pictures and floating
//! anchors.

use std::fmt::Write;

use super::Generator;
use crate::drawingml::Palette;
use crate::drawingml::Theme;
use crate::fonts::FontSet;
use crate::markup::{pt, string_on_one_line};
use crate::model::{
    Block, ChartPart, HeaderFooters, Image, PageSetup, Placement, Position, PositionFrom, Row,
    Section, SectionStart,
};
use crate::styles::ThemeFonts;

impl Generator<'_> {
    /// Starts section `index`: its page setup, columns, header and footer,
    /// and page numbering. Typst begins a new page on every `set page`, so a
    /// continuous section break that changes nothing on the page writes
    /// nothing, and one that does starts a new page (`continuous-sections`).
    /// Returns whether the section's blocks go in a `columns` block: a
    /// continuous section with columns of its own on a one-column page.
    pub(super) fn section(
        &mut self,
        index: usize,
        section: &Section,
        previous: Option<&Section>,
    ) -> bool {
        self.page_start = false;
        let columns = section.columns.page_count();
        if let Some(previous) = previous {
            let same_page = previous.page == section.page
                && previous.headers == section.headers
                && previous.footers == section.footers;
            match section.start {
                SectionStart::Continuous if same_page && columns == self.page_columns => {
                    self.restart_numbering(&section.page);
                    return false;
                }
                SectionStart::Continuous if same_page && self.page_columns == 1 => {
                    self.restart_numbering(&section.page);
                    return true;
                }
                SectionStart::Continuous => {
                    self.approximations.insert("continuous-sections");
                }
                SectionStart::EvenPage => {
                    self.out.push_str("#pagebreak(weak: true, to: \"even\")\n")
                }
                SectionStart::OddPage => self.out.push_str("#pagebreak(weak: true, to: \"odd\")\n"),
                SectionStart::NextPage => {}
            }
        }
        let page = section.page;
        self.page = page;
        // Word moves the text clear of a header or footer taller than its
        // margin.
        let margin_top = self
            .stories_height(&section.headers)
            .map_or(page.margin_top, |h| {
                page.margin_top.max(page.header_distance + h)
            });
        let margin_bottom = self
            .stories_height(&section.footers)
            .map_or(page.margin_bottom, |h| {
                page.margin_bottom.max(page.footer_distance + h)
            });
        self.body_top = margin_top;
        self.body_bottom = page.height - margin_bottom;
        let _ = writeln!(
            self.out,
            "#set page(width: {}, height: {}, margin: (top: {}, right: {}, bottom: {}, left: {}), columns: {columns})",
            pt(page.width),
            pt(page.height),
            pt(margin_top),
            pt(page.margin_right),
            pt(margin_bottom),
            pt(page.margin_left),
        );
        if columns > 1 {
            let _ = writeln!(
                self.out,
                "#set columns(gutter: {})",
                pt(section.columns.gap)
            );
        }
        self.page_columns = columns;
        let _ = writeln!(self.out, "#metadata(none) <{}>", section_label(index));
        self.headers_and_footers(index, section);
        self.restart_numbering(&page);
        self.page_start = true;
        false
    }

    fn restart_numbering(&mut self, page: &PageSetup) {
        if let Some(start) = page.number_start {
            let _ = writeln!(self.out, "#counter(page).update({start})");
        }
    }

    /// Word's header and footer stories as Typst page header/footer: the
    /// header hangs from `w:header` below the page top, the footer stands on
    /// `w:footer` above the page bottom, inside the margins.
    fn headers_and_footers(&mut self, index: usize, section: &Section) {
        if section.headers.is_empty() && section.footers.is_empty() {
            if index > 0 {
                self.out.push_str("#set page(header: none, footer: none)\n");
            }
            return;
        }
        let page = section.page;
        let header = self.story_switch(&section.headers, &page, index);
        let footer = self.story_switch(&section.footers, &page, index);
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

    /// The height of the tallest of these stories, each line of text taken
    /// as one (as headers and footers mostly are); `None` when there is none
    /// or one holds something of unknown height.
    fn stories_height(&self, stories: &HeaderFooters) -> Option<f64> {
        [&stories.default, &stories.first, &stories.even]
            .into_iter()
            .flatten()
            .map(|blocks| self.least_height(blocks))
            .try_fold(None, |tallest: Option<f64>, height| {
                height.map(|h| Some(tallest.map_or(h, |t| t.max(h))))
            })
            .flatten()
    }

    /// The height `blocks` take when every paragraph is one line; `None`
    /// when they hold a break or a frame in the text.
    pub(super) fn least_height(&self, blocks: &[Block]) -> Option<f64> {
        blocks.iter().try_fold(0.0, |height, block| {
            let own = match block {
                Block::Paragraph(paragraph) => {
                    let (above, below) = self.line_box(paragraph);
                    let props = &paragraph.props;
                    above
                        + below
                        + props.space_before.unwrap_or(0.0)
                        + props.space_after.unwrap_or(0.0)
                }
                Block::Table(table) => table
                    .rows
                    .iter()
                    .map(|row| self.least_row_height(row))
                    .sum(),
                // Placed on the page, not in the text.
                Block::Frame(frame) if frame.vertical.from != PositionFrom::Text => 0.0,
                _ => return None,
            };
            Some(height + own)
        })
    }

    fn least_row_height(&self, row: &Row) -> f64 {
        row.cells
            .iter()
            .filter(|cell| cell.row_span == 1)
            .filter_map(|cell| {
                let text = self.least_height(&cell.blocks)?;
                Some(cell.margins.top + text + cell.margins.bottom)
            })
            .fold(row.min_height.unwrap_or(0.0), f64::max)
    }

    /// Code that picks the first, even or default story of a page; "first"
    /// is the first page of the section.
    fn story_switch(&mut self, stories: &HeaderFooters, page: &PageSetup, index: usize) -> String {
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
            "context {{ let p = here().page(); if p == locate(<{}>).page() {{ {first} }} else if calc.even(p) {{ {even} }} else {{ {default} }} }}",
            section_label(index)
        )
    }

    /// The Typst markup of a header or footer story.
    fn story(&mut self, blocks: &[Block]) -> String {
        self.in_story = true;
        let story = self.capture(|g| g.blocks(blocks, false));
        self.in_story = false;
        story
    }
}

/// The label marking where section `index` starts.
fn section_label(index: usize) -> String {
    format!("bloomcast-section-{index}")
}

/// `image(...)` for a picture of the document at its Word size.
pub(super) fn image_call(image: &Image, fonts: &FontSet) -> String {
    if let Some(chart) = &image.chart {
        return chart_call(chart, image.width, image.height, fonts);
    }
    format!(
        "image({}, width: {}, height: {}, fit: \"stretch\")",
        string_on_one_line(&image.path),
        pt(image.width.max(MIN_IMAGE_SIZE)),
        pt(image.height.max(MIN_IMAGE_SIZE)),
    )
}

/// A chart in a document, drawn with the document theme's colours and
/// fonts; an empty box if it cannot be read (`chart::check` passed it).
fn chart_call(chart: &ChartPart, width: f64, height: f64, fonts: &FontSet) -> String {
    let theme = chart
        .theme
        .as_deref()
        .and_then(|bytes| crate::xml::parse("theme", bytes).ok());
    let palette = Palette::new(Theme::read(theme.as_ref()), None);
    let theme_fonts = ThemeFonts::read(theme.as_ref());
    let host = crate::chart::Host {
        fonts,
        palette: &palette,
        major: theme_fonts.major.as_deref(),
        minor: theme_fonts.minor.as_deref(),
        size: 10.0,
        cells: None,
    };
    crate::chart::markup(&chart.part, &chart.xml, width, height, &host)
        .unwrap_or_else(|_| format!("box(width: {}, height: {})", pt(width), pt(height)))
}

/// Typst draws nothing for a zero size; Word still shows a hairline.
const MIN_IMAGE_SIZE: f64 = 0.5;

/// The page coordinate of something `size` long on an axis of the page, or
/// `None` when it is placed from the text.
fn absolute(position: Position, size: f64, page: f64, margins: (f64, f64)) -> Option<f64> {
    let (start, span) = match position.from {
        PositionFrom::Page => (0.0, page),
        PositionFrom::Margin => (margins.0, page - margins.0 - margins.1),
        PositionFrom::Text => return None,
    };
    Some(position.place.along(start, span, size))
}

/// The top on the page of something `height` tall, unless placed from the
/// text.
pub(super) fn page_y(vertical: Position, height: f64, page: &PageSetup) -> Option<f64> {
    absolute(
        vertical,
        height,
        page.height,
        (page.margin_top, page.margin_bottom),
    )
}

/// `body` of the given size placed from the top-left of the enclosing
/// block (text-relative axes) or, through `here()`, from the page or margin.
pub(super) fn place_code(
    horizontal: Position,
    vertical: Position,
    (width, height): (f64, f64),
    body: &str,
    page: &PageSetup,
) -> String {
    let x = absolute(
        horizontal,
        width,
        page.width,
        (page.margin_left, page.margin_right),
    );
    let y = page_y(vertical, height, page);
    let relative = |place: Placement| match place {
        Placement::Offset(offset) => pt(offset),
        _ => "0pt".to_string(),
    };
    let align = match horizontal.place {
        _ if x.is_some() => "left",
        Placement::Center => "center",
        Placement::End => "right",
        Placement::Start | Placement::Offset(_) => "left",
    };
    let dx = x.map_or_else(
        || relative(horizontal.place),
        |x| format!("{} - here().position().x", pt(x)),
    );
    let dy = y.map_or_else(
        || relative(vertical.place),
        |y| format!("{} - here().position().y", pt(y)),
    );
    let prefix = if x.is_some() || y.is_some() {
        "#context "
    } else {
        "#"
    };
    format!("{prefix}place(top + {align}, dx: {dx}, dy: {dy}, {body})")
}
