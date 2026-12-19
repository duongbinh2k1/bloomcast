//! Preset geometry: the outlines PowerPoint draws for a shape, with their
//! fill and stroke, and its dash patterns.

use super::render::Render;
use super::shape::{Fill, Frame};
use crate::markup::{pt, string};

impl Render<'_> {
    /// The shape's outline geometry with its fill and stroke, at 0,0.
    pub(super) fn geometry(
        &mut self,
        geometry: &str,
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
        let fill_arg = paint.map(|p| format!(", fill: {p}")).unwrap_or_default();
        let stroke_arg = stroke.map(|s| format!(", stroke: {s}")).unwrap_or_default();
        let mut drawn = match geometry {
            "rect" | "flowChartProcess" | "snip1Rect" | "frame" => {
                format!("rect(width: {w}, height: {h}{fill_arg}{stroke_arg})")
            }
            "roundRect" | "flowChartAlternateProcess" => format!(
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
            "triangle" | "rtTriangle" | "diamond" | "parallelogram" | "trapezoid" | "pentagon"
            | "hexagon" | "rightArrow" | "leftArrow" | "chevron" | "homePlate" => {
                let points = polygon(geometry, frame.w, frame.h);
                format!(
                    "polygon({}{fill_arg}{stroke_arg})",
                    points
                        .iter()
                        .map(|(x, y)| format!("({}, {})", pt(*x), pt(*y)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            _ => {
                self.unsupported.insert("shapes");
                return None;
            }
        };
        if let Fill::Image(path) = fill {
            drawn = format!(
                "box(width: {w}, height: {h}, clip: true{stroke_arg}, image({}, width: {w}, height: {h}, fit: \"stretch\"))",
                string(path)
            );
            if geometry != "rect" {
                self.approximations.insert("picture-fills");
            }
        }
        if (frame.flip_h || frame.flip_v) && !matches!(geometry, "rect" | "roundRect" | "ellipse") {
            drawn = format!(
                "scale(x: {}%, y: {}%, origin: center + horizon, reflow: false, {drawn})",
                if frame.flip_h { -100 } else { 100 },
                if frame.flip_v { -100 } else { 100 }
            );
        }
        Some(drawn)
    }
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

/// Corners of the simple preset polygons, at their default adjustments.
fn polygon(geometry: &str, w: f64, h: f64) -> Vec<(f64, f64)> {
    let short = w.min(h);
    match geometry {
        "triangle" => vec![(w / 2.0, 0.0), (w, h), (0.0, h)],
        "rtTriangle" => vec![(0.0, 0.0), (w, h), (0.0, h)],
        "diamond" => vec![(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)],
        "parallelogram" => {
            let a = short * 0.25;
            vec![(a, 0.0), (w, 0.0), (w - a, h), (0.0, h)]
        }
        "trapezoid" => {
            let a = short * 0.25;
            vec![(a, 0.0), (w - a, 0.0), (w, h), (0.0, h)]
        }
        "pentagon" => vec![
            (w / 2.0, 0.0),
            (w, h * 0.382),
            (w * 0.809, h),
            (w * 0.191, h),
            (0.0, h * 0.382),
        ],
        "hexagon" => {
            let a = short * 0.25;
            vec![
                (a, 0.0),
                (w - a, 0.0),
                (w, h / 2.0),
                (w - a, h),
                (a, h),
                (0.0, h / 2.0),
            ]
        }
        "rightArrow" => {
            let head = (short * 0.5).min(w);
            vec![
                (0.0, h * 0.25),
                (w - head, h * 0.25),
                (w - head, 0.0),
                (w, h / 2.0),
                (w - head, h),
                (w - head, h * 0.75),
                (0.0, h * 0.75),
            ]
        }
        "leftArrow" => {
            let head = (short * 0.5).min(w);
            vec![
                (w, h * 0.25),
                (head, h * 0.25),
                (head, 0.0),
                (0.0, h / 2.0),
                (head, h),
                (head, h * 0.75),
                (w, h * 0.75),
            ]
        }
        "chevron" => {
            let a = (short * 0.5).min(w / 2.0);
            vec![
                (0.0, 0.0),
                (w - a, 0.0),
                (w, h / 2.0),
                (w - a, h),
                (0.0, h),
                (a, h / 2.0),
            ]
        }
        // homePlate
        _ => {
            let a = (short * 0.5).min(w);
            vec![(0.0, 0.0), (w - a, 0.0), (w, h / 2.0), (w - a, h), (0.0, h)]
        }
    }
}
