//! Shape geometry: rectangles, ellipses and lines drawn as such, any other
//! preset or custom geometry from its definition (`drawingml::geometry`),
//! with the shape's fill and stroke; and dash patterns.

use super::render::Render;
use super::shape::{Fill, Frame};
use crate::drawingml::geometry::{Definition, FillMode};
use crate::markup::{pt, string};
use crate::xml::Element;

/// A shape's geometry: a preset by name with the shape's own adjust
/// values, or a custom one.
pub(crate) enum Geometry<'e> {
    Preset {
        name: &'e str,
        adjust: Vec<(String, String)>,
    },
    Custom(&'e Element),
}

impl<'e> Geometry<'e> {
    /// The geometry `spPr` gives (`a:prstGeom` or `a:custGeom`); `None`
    /// when it gives none.
    pub(crate) fn of(properties: &'e Element) -> Option<Self> {
        if let Some(preset) = properties.child("prstGeom") {
            let adjust = preset
                .child("avLst")
                .map(|list| {
                    list.elements()
                        .filter_map(|g| {
                            Some((g.attr("name")?.to_string(), g.attr("fmla")?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            return Some(Geometry::Preset {
                name: preset.attr("prst").unwrap_or("rect"),
                adjust,
            });
        }
        properties.child("custGeom").map(Geometry::Custom)
    }

    /// A plain rectangle.
    pub(crate) const RECT: Geometry<'static> = Geometry::Preset {
        name: "rect",
        adjust: Vec::new(),
    };

    /// Where the text of a `w` × `h` points shape goes, from its top-left
    /// corner: the geometry's text rectangle, or the whole frame.
    pub(crate) fn text_area(&self, w: f64, h: f64) -> [f64; 4] {
        let rect = match self {
            Geometry::Preset { name, adjust } => {
                Definition::preset(name).and_then(|d| d.text_rect(w, h, adjust))
            }
            Geometry::Custom(element) => {
                Definition::custom(element).and_then(|d| d.text_rect(w, h, &[]))
            }
        };
        rect.map_or([0.0, 0.0, w, h], |[l, t, r, b]| [l, t, r - l, b - t])
    }

    fn name(&self) -> &str {
        match self {
            Geometry::Preset { name, .. } => name,
            Geometry::Custom(_) => "custom",
        }
    }
}

impl Render<'_> {
    /// The shape's outline geometry with its fill and stroke, at 0,0.
    pub(super) fn geometry(
        &mut self,
        geometry: &Geometry<'_>,
        frame: &Frame,
        fill: &Fill,
        stroke: Option<&str>,
    ) -> Option<String> {
        let paint = match fill {
            Fill::None => None,
            Fill::Paint(p) => Some(p.clone()),
            Fill::Image(_) => None,
        };
        if paint.is_none() && stroke.is_none() && !matches!(fill, Fill::Image(_)) {
            return None;
        }
        let (w, h) = (pt(frame.w), pt(frame.h));
        let fill_arg = paint
            .as_ref()
            .map(|p| format!(", fill: {p}"))
            .unwrap_or_default();
        let stroke_arg = stroke.map(|s| format!(", stroke: {s}")).unwrap_or_default();
        let plain = matches!(geometry, Geometry::Preset { adjust, .. } if adjust.is_empty());
        let name = geometry.name();
        // A picture fills the shape's box, clipped to it.
        let mut drawn = if let Fill::Image(path) = fill {
            if name != "rect" {
                self.approximations.insert("picture-fills");
            }
            format!(
                "box(width: {w}, height: {h}, clip: true{stroke_arg}, image({}, width: {w}, height: {h}, fit: \"stretch\"))",
                string(path)
            )
        } else {
            match name {
                "rect" | "flowChartProcess" => {
                    format!("rect(width: {w}, height: {h}{fill_arg}{stroke_arg})")
                }
                "roundRect" | "flowChartAlternateProcess" if plain => format!(
                    "rect(width: {w}, height: {h}, radius: {}{fill_arg}{stroke_arg})",
                    pt(frame.w.min(frame.h) * 0.166_67)
                ),
                "ellipse" | "flowChartConnector" => {
                    format!("ellipse(width: {w}, height: {h}{fill_arg}{stroke_arg})")
                }
                "line" | "straightConnector1" => {
                    let stroke = stroke?;
                    let (start, end) = if frame.flip_h != frame.flip_v {
                        (format!("(0pt, {h})"), format!("({w}, 0pt)"))
                    } else {
                        ("(0pt, 0pt)".to_string(), format!("({w}, {h})"))
                    };
                    return Some(format!(
                        "line(start: {start}, end: {end}, stroke: {stroke})"
                    ));
                }
                _ => self.outline(geometry, frame, paint.as_deref(), stroke)?,
            }
        };
        if (frame.flip_h || frame.flip_v) && !matches!(name, "rect" | "roundRect" | "ellipse") {
            drawn = format!(
                "scale(x: {}%, y: {}%, origin: center + horizon, reflow: false, {drawn})",
                if frame.flip_h { -100 } else { 100 },
                if frame.flip_v { -100 } else { 100 }
            );
        }
        Some(drawn)
    }

    /// Any other geometry, from its definition: a `curve` per path in a
    /// box of the shape's size. Reported when it cannot be drawn.
    fn outline(
        &mut self,
        geometry: &Geometry<'_>,
        frame: &Frame,
        paint: Option<&str>,
        stroke: Option<&str>,
    ) -> Option<String> {
        let custom;
        let (definition, adjust) = match geometry {
            Geometry::Preset { name, adjust } => (Definition::preset(name), adjust.as_slice()),
            Geometry::Custom(element) => {
                custom = Definition::custom(element);
                (custom.as_ref(), [].as_slice())
            }
        };
        let Some(definition) = definition else {
            self.unsupported.insert("shapes");
            return None;
        };
        let curves: Vec<String> = definition
            .outlines(frame.w, frame.h, adjust)
            .into_iter()
            .filter_map(|outline| {
                let fill = paint.and_then(|p| shade(p, outline.fill));
                let stroke = stroke.filter(|_| outline.stroke);
                (fill.is_some() || stroke.is_some()).then(|| {
                    format!(
                        "place(top + left, curve(fill: {}, stroke: {}, {}))",
                        fill.as_deref().unwrap_or("none"),
                        stroke.unwrap_or("none"),
                        outline.elements.join(", ")
                    )
                })
            })
            .collect();
        (!curves.is_empty()).then(|| {
            format!(
                "box(width: {}, height: {}, {{ {} }})",
                pt(frame.w),
                pt(frame.h),
                curves.join("; ")
            )
        })
    }
}

/// A path's fill from the shape's: as is, none, or lighter or darker, as
/// Office shades the faces of 3-D-looking presets.
fn shade(paint: &str, mode: FillMode) -> Option<String> {
    let by = |method: &str, amount: u8| {
        // Only a colour can be lightened; a gradient is left as it is.
        if paint.starts_with("rgb(") {
            format!("{paint}.{method}({amount}%)")
        } else {
            paint.to_string()
        }
    };
    Some(match mode {
        FillMode::Norm => paint.to_string(),
        FillMode::None => return None,
        FillMode::Lighten => by("lighten", 40),
        FillMode::LightenLess => by("lighten", 20),
        FillMode::Darken => by("darken", 40),
        FillMode::DarkenLess => by("darken", 20),
    })
}

/// DrawingML preset dashes → Typst dash patterns (`None` for solid).
pub(super) fn dash(value: &str) -> Option<&'static str> {
    Some(match value {
        "solid" => return None,
        "dot" | "sysDot" => "dotted",
        "dash" | "sysDash" => "dashed",
        "lgDash" => "loosely-dashed",
        _ => "dash-dotted",
    })
}
