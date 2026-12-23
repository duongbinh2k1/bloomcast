//! Word shapes and groups (`wps:wsp`, `wpg:wgp`): kept as DrawingML for the
//! renderer slides and sheets use, their text boxes read as the document's
//! own paragraphs.

use std::sync::Arc;

use super::Reader;
use crate::drawing::Frame;
use crate::model::{Shape, TextBox};
use crate::slides::anchored::DrawingPart;
use crate::slides::{Layer, emu};
use crate::xml::Element;

/// Word's default left and right text box insets (`lIns`, `rIns`), in points.
const INSET_X: f64 = 7.2;

impl Reader<'_> {
    /// The shape or group of `graphic` (an `a:graphicData`) drawn in
    /// `frame`; `None` when the renderer could not draw it as Word does.
    pub(super) fn shape(&mut self, graphic: &Element, frame: &Frame) -> Option<Shape> {
        let mut text_boxes = Vec::new();
        for object in graphic.elements() {
            self.text_boxes(object, &mut text_boxes)?;
        }
        let layer = Layer::new(String::new(), graphic.clone(), self.relationships.clone());
        Some(Shape {
            width: frame.width,
            height: frame.height,
            drawing: Arc::new(DrawingPart::new(self.package, layer)),
            design: Arc::clone(&self.design),
            text_boxes,
        })
    }

    /// The text boxes of `object` and the shapes in it, in the order the
    /// renderer draws them (document order, a group's shapes in turn).
    fn text_boxes(&mut self, object: &Element, out: &mut Vec<TextBox>) -> Option<()> {
        match object.name.as_str() {
            "wsp" => {
                let xfrm = object.child("spPr").and_then(|p| p.child("xfrm"))?;
                if object.child("linkedTxbx").is_some() {
                    // The rest of a story flowing through linked boxes.
                    return None;
                }
                if let Some(content) = object.child("txbx").and_then(|t| t.child("txbxContent")) {
                    out.push(self.text_box(content, xfrm, object.child("bodyPr")));
                }
            }
            "wgp" | "grpSp" => {
                object.child("grpSpPr").and_then(|p| p.child("xfrm"))?;
                for child in object.elements() {
                    self.text_boxes(child, out)?;
                }
            }
            // Pictures and the properties of shapes and groups.
            _ => {}
        }
        Some(())
    }

    /// The paragraphs and tables of a text box, read apart from the
    /// paragraph holding its shape.
    fn text_box(&mut self, content: &Element, xfrm: &Element, body: Option<&Element>) -> TextBox {
        let inset = |key: &str| emu(body.and_then(|b| b.attr(key))).unwrap_or(INSET_X);
        let width = emu(xfrm.child("ext").and_then(|e| e.attr("cx"))).unwrap_or(0.0);
        let open_fields = std::mem::take(&mut self.fields);
        let mut blocks = Vec::new();
        for child in content.elements() {
            self.block(child, &mut blocks);
        }
        self.fields = open_fields;
        TextBox {
            width: (width - inset("lIns") - inset("rIns")).max(0.0),
            blocks,
        }
    }
}
