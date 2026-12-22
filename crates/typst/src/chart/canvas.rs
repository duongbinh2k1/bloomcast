//! Typst drawing commands and the text measurements the layout uses.

use super::read::TextStyle;
use super::{Host, scheme};
use crate::drawingml::Paint;
use crate::markup::{pt, string, text_with_line_breaks};

/// Drawing commands, as Typst markup.
#[derive(Default)]
pub(super) struct Canvas {
    pub out: String,
}

/// An outline as drawn: its paint, thickness and whether it is dashed.
pub(super) type Pen = (Paint, f64, bool);

/// A text style with every property decided.
#[derive(Debug, Clone)]
pub(super) struct Font {
    pub family: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub colour: Paint,
}

/// A rectangle in points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Canvas {
    pub fn rect(&mut self, r: Rect, fill: Option<Paint>, stroke: Option<Pen>) {
        if fill.is_none() && stroke.is_none() || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        self.out.push_str(&format!(
            "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, fill: {}, stroke: {}))",
            pt(r.x),
            pt(r.y),
            pt(r.w),
            pt(r.h),
            fill.map_or("none".to_string(), Paint::markup),
            stroke_markup(stroke),
        ));
    }

    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), stroke: Pen) {
        self.out.push_str(&format!(
            "#place(top + left, line(start: ({}, {}), end: ({}, {}), stroke: {}))",
            pt(from.0),
            pt(from.1),
            pt(to.0),
            pt(to.1),
            stroke_markup(Some(stroke)),
        ));
    }

    /// A curve through `commands` (Typst `curve.*` calls).
    pub fn curve(&mut self, commands: &[String], fill: Option<Paint>, stroke: Option<Pen>) {
        if commands.is_empty() || fill.is_none() && stroke.is_none() {
            return;
        }
        self.out.push_str(&format!(
            "#place(top + left, curve(fill: {}, stroke: {}, {}))",
            fill.map_or("none".to_string(), Paint::markup),
            stroke_markup(stroke),
            commands.join(", "),
        ));
    }

    /// Text in a box, aligned within it (`left`, `center`, `right` with
    /// `top`, `horizon`, `bottom`); it wraps at the box's width.
    pub fn text(&mut self, r: Rect, align: &str, text: &str, font: &Font, rotate: f64) {
        if text.is_empty() {
            return;
        }
        let body = format!(
            "box(width: {}, height: {}, align({align}, text(font: {}, size: {}, fill: {}{}{})[{}]))",
            pt(r.w),
            pt(r.h),
            string(&font.family),
            pt(font.size),
            font.colour.markup(),
            if font.bold { ", weight: \"bold\"" } else { "" },
            if font.italic {
                ", style: \"italic\""
            } else {
                ""
            },
            text_with_line_breaks(text),
        );
        if rotate == 0.0 {
            self.out.push_str(&format!(
                "#place(top + left, dx: {}, dy: {}, {body})",
                pt(r.x),
                pt(r.y)
            ));
        } else {
            // Rotated about the box's centre, which stays put.
            self.out.push_str(&format!(
                "#place(top + left, dx: {}, dy: {}, rotate({rotate}deg, origin: center + horizon, {body}))",
                pt(r.x),
                pt(r.y)
            ));
        }
    }
}

/// Straight segments through `points`, `closed` back to the first.
pub(super) fn straight(points: &[(f64, f64)], closed: bool) -> Vec<String> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let verb = if i == 0 { "move" } else { "line" };
            format!("curve.{verb}({})", point(p.0, p.1))
        })
        .chain(closed.then(|| "curve.close(mode: \"straight\")".to_string()))
        .collect()
}

pub(super) fn point(x: f64, y: f64) -> String {
    format!("({}, {})", pt(x), pt(y))
}

pub(super) fn stroke_markup(stroke: Option<Pen>) -> String {
    match stroke {
        None => "none".to_string(),
        Some((paint, width, dashed)) => format!(
            "(paint: {}, thickness: {}{})",
            paint.markup(),
            pt(width.max(0.25)),
            if dashed { ", dash: \"dashed\"" } else { "" }
        ),
    }
}

/// What the layout measures text with.
pub(super) struct Measure<'h, 'a> {
    pub host: &'h Host<'a>,
}

impl Measure<'_, '_> {
    pub fn font(&self, style: &TextStyle) -> Font {
        let (family, _) = self
            .host
            .fonts
            .resolve(style.font.as_deref().or(self.host.minor));
        Font {
            family,
            size: style.size.unwrap_or(self.host.size),
            bold: style.bold.unwrap_or(false),
            italic: style.italic.unwrap_or(false),
            colour: style
                .colour
                .unwrap_or_else(|| Paint::solid(scheme(self.host.palette, "tx1"))),
        }
    }

    pub fn width(&self, text: &str, font: &Font) -> f64 {
        text.split('\n')
            .map(|line| {
                self.host
                    .fonts
                    .advance(&font.family, font.bold, line)
                    .unwrap_or(line.chars().count() as f64 * 0.55)
                    * font.size
            })
            .fold(0.0, f64::max)
    }

    pub fn line(&self, font: &Font) -> f64 {
        let m = self.host.fonts.line_metrics(&font.family);
        (m.ascent + m.descent).max(1.0) * font.size
    }

    /// Height of `text` wrapped at `width`.
    pub fn height(&self, text: &str, font: &Font, width: f64) -> f64 {
        let lines: f64 = text
            .split('\n')
            .map(|l| (self.width(l, font) / width.max(1.0)).ceil().max(1.0))
            .sum();
        lines * self.line(font)
    }
}
