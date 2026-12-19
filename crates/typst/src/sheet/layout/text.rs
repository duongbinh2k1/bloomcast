//! A cell's text: the value shown with its number format and fonts, and
//! its markup, kept on one line, shrunk, filled with `#`, or run over empty
//! neighbours when it does not fit.

use super::cell::Slot;
use super::{Block, Gen, PAD_Y};
use crate::drawingml::Rgb;
use crate::markup::{family, pt, rgb, text_with_line_breaks};
use crate::sheet::formula::Value;
use crate::sheet::numfmt;
use crate::sheet::style::{self, Dxf, Font, Format, Script, Underline};
use crate::sheet::{Cell, Run};

/// A cell's text, ready to write.
pub(super) struct Text {
    pub runs: Vec<(String, Font)>,
    pub colour: Option<Rgb>,
    /// Right-aligned when the format says General.
    pub numeric: bool,
    pub centred: bool,
    pub number: bool,
}

/// The room a cell's text has, and how it is aligned in it.
pub(super) struct Placement {
    /// Width inside the padding, scaled points.
    pub avail: f64,
    /// Height of the rows the cell spans, scaled points.
    pub height: f64,
    pub horizontal: &'static str,
    pub vertical: &'static str,
}

impl Gen<'_> {
    /// The value shown in a cell, formatted, with the conditional format
    /// `dxf` over the cell's format.
    pub(super) fn text(&mut self, cell: &Cell, format: &Format, dxf: Option<&Dxf>) -> Option<Text> {
        let font = dxf_font(&format.font, dxf);
        if let Value::Text(_) = &cell.value
            && let Some(runs) = &cell.runs
            && !runs.is_empty()
        {
            return Some(self.rich_text(runs, &font));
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

    /// Rich text: each run with what its properties set over `font`.
    fn rich_text(&self, runs: &[Run], font: &Font) -> Text {
        let runs = runs
            .iter()
            .map(|r| {
                let f = r.props.as_ref().map_or_else(
                    || font.clone(),
                    |p| style::run_font(p, font, &self.book.theme),
                );
                (r.text.clone(), f)
            })
            .collect();
        Text {
            runs,
            colour: None,
            numeric: false,
            centred: false,
            number: false,
        }
    }

    /// The markup of a cell's text that does not wrap: on one line, shrunk
    /// or filled with `#` when the format asks, else run over the empty
    /// cells beside it.
    pub(super) fn content(
        &mut self,
        block: &Block<'_>,
        slot: &Slot,
        text: &Text,
        format: &Format,
        place: &Placement,
    ) -> String {
        let s = block.scale;
        if format.wrap {
            return self.runs(&text.runs, text.colour, s, false);
        }
        let natural = self.measure(&text.runs) * s;
        if natural <= place.avail + 0.01 {
            return self.runs(&text.runs, text.colour, s, true);
        }
        if format.shrink {
            let factor = (place.avail / natural).max(0.1);
            return self.runs(&text.runs, text.colour, s * factor, true);
        }
        // Excel fills a number that does not fit with #.
        if text.number && !format.number.eq_ignore_ascii_case("general") {
            return self.hashes(text, place.avail, s);
        }
        self.overflow(block, slot, text, place, natural)
    }

    /// As many `#` as fit `avail`, in the text's first font.
    fn hashes(&mut self, text: &Text, avail: f64, s: f64) -> String {
        let font = &text.runs[0].1;
        let hash_width = self.measure(&[("#".to_string(), font.clone())]) * s;
        let count = if hash_width > 0.0 {
            (avail / hash_width).floor() as usize
        } else {
            1
        };
        let filled = vec![("#".repeat(count.max(1)), font.clone())];
        self.runs(&filled, text.colour, s, true)
    }

    /// Text `natural` wide that runs over the empty cells beside it, and
    /// stops at a full one, clipped there.
    fn overflow(
        &mut self,
        block: &Block<'_>,
        slot: &Slot,
        text: &Text,
        place: &Placement,
        natural: f64,
    ) -> String {
        let s = block.scale;
        let avail = place.avail;
        let (left, right) = self.free_space(block, slot.x, slot.y, slot.colspan);
        let (box_width, align) = match place.horizontal {
            "right" => (avail + left, "right"),
            "center" => (avail + 2.0 * left.min(right), "center"),
            _ => (avail + right, "left"),
        };
        let vertical = place.vertical;
        let body = self.runs(&text.runs, text.colour, s, true);
        format!(
            "#place({align} + {vertical}, box(width: {}, height: {}, clip: true, align({align} + {vertical}, box(width: {})[{body}])))",
            pt(box_width),
            pt((place.height - 2.0 * PAD_Y * s).max(0.0)),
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
    pub(super) fn runs(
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
            let name = self.family(font.name.as_deref());
            let fill = colour.or(font.colour);
            let style = format!(
                "text(font: {}, size: {}{}{}{})",
                family(&name),
                pt(font.size * scale),
                if font.bold { ", weight: \"bold\"" } else { "" },
                if font.italic {
                    ", style: \"italic\""
                } else {
                    ""
                },
                fill.map(|c| format!(", fill: {}", rgb(c)))
                    .unwrap_or_default(),
            );
            let mut piece = format!("#{style}[{}]", text_with_line_breaks(&text));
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

/// A cell's font with what a conditional format sets over it.
fn dxf_font(font: &Font, dxf: Option<&Dxf>) -> Font {
    let mut font = font.clone();
    if let Some(d) = dxf {
        font.bold = d.bold.unwrap_or(font.bold);
        font.italic = d.italic.unwrap_or(font.italic);
        font.strike = d.strike.unwrap_or(font.strike);
        font.underline = d.underline.unwrap_or(font.underline);
        font.colour = d.colour.or(font.colour);
    }
    font
}
