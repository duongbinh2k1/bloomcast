//! One table cell: its format with any conditional format over it, fill,
//! borders, alignment and padding, text, the charts drawn from it, and a
//! strut keeping its row as tall as stored.

use std::fmt::Write;

use super::text::{Placement, Text};
use super::{Block, Gen, INDENT, Overlay, PAD_X, PAD_Y, row_height};
use crate::drawingml::Rgb;
use crate::markup::{pt, rgb};
use crate::sheet::Area;
use crate::sheet::conditional;
use crate::sheet::style::{Border, Dash, Dxf, Edge, Format, Horizontal, Vertical};

/// Where a cell goes in its table.
pub(super) struct Slot {
    /// Table column and row of its first cell.
    pub x: usize,
    pub y: usize,
    pub colspan: usize,
    pub rowspan: usize,
    /// The sheet cells it covers (one, or a merged range).
    pub area: Area,
    /// The row's stored height, scaled, when the cell holds its strut.
    pub strut: Option<f64>,
}

/// How a cell's text sits in it: Typst alignments and the padding on
/// either side (scaled points).
struct Alignment {
    horizontal: &'static str,
    vertical: &'static str,
    pad_left: f64,
    pad_right: f64,
}

impl Alignment {
    /// The cell's `align` and `inset`.
    fn markup(&self, s: f64) -> String {
        format!(
            "align: {} + {}, inset: (left: {}, right: {}, y: {})",
            self.horizontal,
            self.vertical,
            pt(self.pad_left),
            pt(self.pad_right),
            pt(PAD_Y * s)
        )
    }
}

impl Gen<'_> {
    /// A `table.cell(…)`, or `None` when the cell shows nothing.
    pub(super) fn cell(&mut self, block: &Block<'_>, slot: &Slot) -> Option<String> {
        let sheet = block.sheet;
        let s = block.scale;
        let (row, col) = (slot.area.top, slot.area.left);
        let data = sheet.cells.get(&(row, col));
        let (format, dxf) = self.cell_format(block.index, data.map_or(0, |c| c.style), row, col);
        let fill = dxf.as_ref().and_then(|d| d.fill).or(format.fill);
        let border = self.merged_border(block, &format, slot.area);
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
        if text.is_none()
            && fill.is_none()
            && !has_border
            && slot.strut.is_none()
            && overlays.is_empty()
        {
            return None;
        }
        let mut look = fill_and_stroke(fill, &border, s);
        let mut content = String::new();
        // The text's inset moves what the cell holds; charts undo it.
        let mut inset = (0.0, 0.0);
        if let Some(text) = text {
            let alignment = self.text_alignment(&format, &text, s);
            look.push(alignment.markup(s));
            inset = (alignment.pad_left, PAD_Y * s);
            content = self.cell_text(block, slot, &text, &format, &alignment);
        }
        place_overlays(&mut content, overlays, inset);
        if let Some(h) = slot.strut {
            content = with_strut(content, h, s);
        }
        let mut attrs = span_attrs(slot, super::headings::offset(block));
        for part in look {
            let _ = write!(attrs, ", {part}");
        }
        Some(format!("table.cell({attrs})[{content}]"))
    }

    /// A cell's format (style `style`, over a table's style), and the
    /// differential format of the conditional formats that apply to it.
    fn cell_format(
        &mut self,
        index: usize,
        style: usize,
        row: u32,
        col: u32,
    ) -> (Format, Option<Dxf>) {
        let format = self.book.cell_format(index, style, row, col).into_owned();
        let dxf = match conditional::formats(self.book, &mut self.evaluator, index, row, col) {
            Ok(d) => d,
            Err(_) => {
                self.unsupported.insert("conditional-formats");
                None
            }
        };
        if dxf.as_ref().is_some_and(|d| d.border.is_set()) {
            self.approximations.insert("conditional-borders");
        }
        (format, dxf)
    }

    /// A cell's borders; the right and bottom edges of a merged range come
    /// from the cells along them.
    fn merged_border(&self, block: &Block<'_>, format: &Format, area: Area) -> Border {
        let edge_format = |r: u32, c: u32| {
            let style = block.sheet.cells.get(&(r, c)).map_or(0, |cell| cell.style);
            self.book.styles.format(style).border
        };
        Border {
            left: format.border.left,
            top: format.border.top,
            right: edge_format(area.top, area.right).right,
            bottom: edge_format(area.bottom, area.left).bottom,
        }
    }

    /// How a cell's text is aligned and padded; the indent goes on the
    /// side the text is aligned to.
    fn text_alignment(&mut self, format: &Format, text: &Text, s: f64) -> Alignment {
        let horizontal = self.horizontal(format.horizontal, text);
        let indent = f64::from(format.indent) * INDENT * s;
        let (pad_left, pad_right) = match horizontal {
            "left" => (PAD_X * s + indent, PAD_X * s),
            "right" => (PAD_X * s, PAD_X * s + indent),
            _ => (PAD_X * s, PAD_X * s),
        };
        Alignment {
            horizontal,
            vertical: vertical(format.vertical),
            pad_left,
            pad_right,
        }
    }

    /// Typst's horizontal alignment of a cell's text; General puts text
    /// left, numbers right, booleans and errors in the centre.
    fn horizontal(&mut self, horizontal: Horizontal, text: &Text) -> &'static str {
        match horizontal {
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
        }
    }

    /// The markup of a cell's text in the room its padding leaves.
    fn cell_text(
        &mut self,
        block: &Block<'_>,
        slot: &Slot,
        text: &Text,
        format: &Format,
        alignment: &Alignment,
    ) -> String {
        let (width, height) = slot_size(block, slot);
        let place = Placement {
            avail: (width - alignment.pad_left - alignment.pad_right).max(0.0),
            height,
            horizontal: alignment.horizontal,
            vertical: alignment.vertical,
        };
        let content = self.content(block, slot, text, format, &place);
        if format.horizontal == Horizontal::Justify {
            format!("#par(justify: true)[{content}]")
        } else {
            content
        }
    }
}

fn vertical(vertical: Vertical) -> &'static str {
    match vertical {
        Vertical::Top => "top",
        Vertical::Center => "horizon",
        Vertical::Bottom => "bottom",
    }
}

/// Width and height of the columns and rows a cell spans, scaled points.
fn slot_size(block: &Block<'_>, slot: &Slot) -> (f64, f64) {
    let sheet = block.sheet;
    let width: f64 = block.cols[slot.x..slot.x + slot.colspan]
        .iter()
        .map(|c| sheet.col(*c).width)
        .sum::<f64>()
        * block.scale;
    let height: f64 = block.all_rows[slot.y..slot.y + slot.rowspan]
        .iter()
        .map(|r| row_height(sheet, *r))
        .sum::<f64>()
        * block.scale;
    (width, height)
}

/// `x`, `y` and any spans of a cell.
/// A cell's position and spans, moved by `offset` for the headings
/// before it.
fn span_attrs(slot: &Slot, offset: (usize, usize)) -> String {
    let mut attrs = format!("x: {}, y: {}", slot.x + offset.0, slot.y + offset.1);
    if slot.colspan > 1 {
        let _ = write!(attrs, ", colspan: {}", slot.colspan);
    }
    if slot.rowspan > 1 {
        let _ = write!(attrs, ", rowspan: {}", slot.rowspan);
    }
    attrs
}

/// Charts placed from the cell's corner, undoing the text's inset.
fn place_overlays(content: &mut String, overlays: Vec<Overlay>, inset: (f64, f64)) {
    for (dx, dy, body) in overlays {
        let _ = write!(
            content,
            "#place(top + left, dx: {}, dy: {}, {body})",
            pt(dx - inset.0),
            pt(dy - inset.1)
        );
    }
}

/// A cell's content kept at least `h` tall (scaled points), as Excel
/// stored its row.
fn with_strut(content: String, h: f64, s: f64) -> String {
    if content.is_empty() {
        format!("#box(height: {})", pt(h))
    } else {
        format!(
            "#grid(columns: (0pt, 1fr), align: horizon, box(height: {}), [{content}])",
            pt(h - 2.0 * PAD_Y * s)
        )
    }
}

/// A cell's `fill` and `stroke`, those it has.
fn fill_and_stroke(fill: Option<Rgb>, border: &Border, s: f64) -> Vec<String> {
    let mut look = Vec::new();
    if let Some(fill) = fill {
        look.push(format!("fill: {}", rgb(fill)));
    }
    let strokes = strokes(border, s);
    if !strokes.is_empty() {
        look.push(format!("stroke: ({strokes})"));
    }
    look
}

fn strokes(border: &Border, scale: f64) -> String {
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
    let paint = rgb(edge.colour.unwrap_or(Rgb::BLACK));
    let thickness = pt(edge.width * scale.max(0.5));
    match edge.dash {
        Dash::Solid => format!("{thickness} + {paint}"),
        Dash::Dashed => format!("(paint: {paint}, thickness: {thickness}, dash: \"dashed\")"),
        Dash::Dotted => format!("(paint: {paint}, thickness: {thickness}, dash: \"dotted\")"),
        Dash::Mixed => format!("(paint: {paint}, thickness: {thickness}, dash: \"dash-dotted\")"),
    }
}
