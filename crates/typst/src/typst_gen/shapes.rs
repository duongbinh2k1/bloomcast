//! Shapes and groups, drawn by the DrawingML renderer slides and sheets
//! use; the text of their text boxes is written here, as the document's
//! own paragraphs.

use super::Generator;
use super::page::image_call;
use crate::markup::{pt, rgb_hex};
use crate::model::{Floating, Rule, RuleAlign, Shape};
use crate::slides::anchored;

/// A horizontal rule: a box across the line, the bar in it at its share of
/// the width.
pub(super) fn rule_call(rule: &Rule) -> String {
    let align = match rule.align {
        RuleAlign::Left => "left",
        RuleAlign::Center => "center",
        RuleAlign::Right => "right",
    };
    format!(
        "#box(width: 100%)[#align({align}, box(width: {}%, height: {}, fill: {}))]",
        rule.share * 100.0,
        pt(rule.height),
        rgb_hex(&rule.color)
    )
}

impl Generator<'_> {
    /// The markup of a floating picture or shape, at its Word size.
    pub(super) fn floating(&mut self, content: &Floating) -> String {
        match content {
            Floating::Image(image) => image_call(image, self.fonts),
            Floating::Shape(shape) => self.shape_call(shape),
        }
    }

    /// A shape drawn in a box of its size, its pictures added to the files.
    pub(super) fn shape_call(&mut self, shape: &Shape) -> String {
        let text_boxes: Vec<String> = shape
            .text_boxes
            .iter()
            .map(|text_box| {
                let saved = self.cell_width.replace(text_box.width);
                let markup = self.capture(|g| g.blocks(&text_box.blocks, false));
                self.cell_width = saved;
                markup
            })
            .collect();
        self.shapes += 1;
        let prefix = format!("shape{}/", self.shapes);
        let source = anchored::Source {
            parts: &shape.drawing.media,
            layer: &shape.drawing.layer,
            design: &shape.design,
            fonts: self.fonts,
            media_prefix: &prefix,
            text_boxes: &text_boxes,
        };
        let drawn = anchored::draw(
            &source,
            &shape.drawing.layer.root,
            (shape.width, shape.height),
        );
        self.files.extend(drawn.files);
        self.substitutions.extend(drawn.substitutions);
        self.approximations.extend(drawn.approximations);
        self.unsupported.extend(drawn.unsupported);
        drawn.markup
    }
}
