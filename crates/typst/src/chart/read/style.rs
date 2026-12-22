//! Fills, outlines and text styles of chart elements (`c:spPr`, `c:txPr`).

use super::Reading;
use super::value::truthy;
use crate::drawingml::{Paint, colour};
use crate::xml::Element;

/// Text properties, each `None` until a level sets it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextStyle {
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub colour: Option<Paint>,
    pub font: Option<String>,
    /// Rotation of the text in degrees (`bodyPr/@rot`), for axis labels.
    pub rotation: Option<f64>,
}

impl TextStyle {
    /// `self` with what `over` sets on top.
    pub fn with(&self, over: &TextStyle) -> TextStyle {
        TextStyle {
            size: over.size.or(self.size),
            bold: over.bold.or(self.bold),
            italic: over.italic.or(self.italic),
            colour: over.colour.or(self.colour),
            font: over.font.clone().or_else(|| self.font.clone()),
            rotation: over.rotation.or(self.rotation),
        }
    }
}

/// A fill: `None` in a field means "not set here".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    None,
    Solid(Paint),
}

/// An outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// `c:ln/a:noFill`: no line at all.
    pub hidden: bool,
    /// `None`: the automatic colour.
    pub paint: Option<Paint>,
    pub width: Option<f64>,
    pub dashed: bool,
}

/// Fill and outline of a shape (`c:spPr`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
}

/// `c:txPr`: the first paragraph's default run properties and the body's rotation.
pub(super) fn text_style(tx: Option<&Element>, host: &Reading<'_>) -> TextStyle {
    let Some(tx) = tx else {
        return TextStyle::default();
    };
    let defaults = tx
        .elements()
        .find(|e| e.name == "p")
        .and_then(|p| p.child("pPr"))
        .and_then(|p| p.child("defRPr"));
    let mut style = run_style(defaults, host);
    style.rotation = tx
        .child("bodyPr")
        .and_then(|b| b.attr("rot"))
        .and_then(|r| r.parse::<f64>().ok())
        .filter(|r| r.abs() <= 5_400_000.0)
        .map(|r| r / 60_000.0);
    style
}

pub(super) fn run_style(properties: Option<&Element>, host: &Reading<'_>) -> TextStyle {
    let Some(p) = properties else {
        return TextStyle::default();
    };
    let flag = |name: &str| p.attr(name).map(truthy);
    TextStyle {
        size: p
            .attr("sz")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|s| s / 100.0)
            .filter(|s| *s > 0.0 && *s < 400.0),
        bold: flag("b"),
        italic: flag("i"),
        colour: fill(p, host).and_then(|f| match f {
            Fill::Solid(paint) => Some(paint),
            Fill::None => None,
        }),
        font: p
            .child("latin")
            .and_then(|l| l.attr("typeface"))
            .filter(|t| !t.is_empty())
            .and_then(|t| match t {
                "+mj-lt" => host.major.map(str::to_string),
                "+mn-lt" => host.minor.map(str::to_string),
                name => Some(name.to_string()),
            }),
        rotation: None,
    }
}

/// `c:spPr`: its fill and outline.
pub fn look(properties: Option<&Element>, host: &Reading<'_>) -> Look {
    let Some(p) = properties else {
        return Look::default();
    };
    let stroke = p.child("ln").map(|ln| {
        let paint = fill(ln, host);
        Stroke {
            hidden: paint == Some(Fill::None),
            paint: match paint {
                Some(Fill::Solid(paint)) => Some(paint),
                _ => None,
            },
            width: ln
                .attr("w")
                .and_then(|w| w.parse::<f64>().ok())
                .map(|w| w / 12_700.0)
                .filter(|w| *w >= 0.0 && *w < 100.0),
            dashed: ln.child_val("prstDash").is_some_and(|d| d != "solid"),
        }
    });
    Look {
        fill: fill(p, host),
        stroke,
    }
}

/// The fill child of `container`: solid, none, or a gradient's first stop.
fn fill(container: &Element, host: &Reading<'_>) -> Option<Fill> {
    container.elements().find_map(|e| match e.name.as_str() {
        "noFill" => Some(Fill::None),
        "solidFill" => colour::of(e, host.palette, None).map(Fill::Solid),
        "gradFill" => e
            .child("gsLst")
            .and_then(|l| l.elements().next())
            .and_then(|stop| colour::of(stop, host.palette, None))
            .map(Fill::Solid),
        "pattFill" => e
            .child("fgClr")
            .and_then(|c| colour::of(c, host.palette, None))
            .map(Fill::Solid),
        _ => None,
    })
}
