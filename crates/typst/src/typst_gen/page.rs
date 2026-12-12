//! Page furniture: header and footer stories, pictures and floating
//! anchors.

use std::fmt::Write;

use super::{Generator, pt, string};
use crate::model::{
    Anchor, Block, Document, Floating, HeaderFooters, Image, PageSetup, Placement, PositionFrom,
};

impl Generator<'_> {
    /// Word's header and footer stories as Typst page header/footer: the
    /// header hangs from `w:header` below the page top, the footer stands on
    /// `w:footer` above the page bottom, inside the margins.
    pub(super) fn headers_and_footers(&mut self, document: &Document) {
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
}

/// `image(...)` for a picture of the document at its Word size.
pub(super) fn image_call(image: &Image) -> String {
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
pub(super) fn anchor_code(anchor: &Anchor, page: &PageSetup) -> String {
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
