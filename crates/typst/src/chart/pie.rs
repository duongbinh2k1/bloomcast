//! Pies and doughnuts: slices from the first angle clockwise, arcs drawn
//! as cubic Béziers, labels inside the slice (or outside when asked).

use super::canvas::{Canvas, Measure, Rect, point};
use super::draw::{label_text, point_fill, resolved_stroke, series_labels};
use super::read::{Chart, Kind, TextStyle};
use super::scheme;
use crate::slides::colour::Paint;

pub(super) fn draw(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    plot: Rect,
    base: &TextStyle,
) {
    let host = measure.host;
    let Some(group) = chart.groups.first() else {
        return;
    };
    let Kind::Pie { hole, first_angle } = group.kind else {
        return;
    };
    let Some(series) = group.series.first() else {
        return;
    };
    let values: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.unwrap_or(0.0).abs())
        .collect();
    let total: f64 = values.iter().sum();
    if total <= 0.0 {
        return;
    }
    let labels = series_labels(group, series);
    let outside = labels.is_some_and(|l| matches!(l.position.as_deref(), Some("outEnd")));
    let font = measure.font(&base.with(&labels.map(|l| l.text.clone()).unwrap_or_default()));
    let margin = if outside {
        measure.line(&font) * 1.6
    } else {
        2.0
    };
    let radius = ((plot.w.min(plot.h)) / 2.0 - margin).max(1.0);
    let (cx, cy) = (plot.x + plot.w / 2.0, plot.y + plot.h / 2.0);
    let inner = radius * hole;
    let border = Paint::solid(scheme(host.palette, "bg1"));
    // Angles in degrees clockwise from 12 o'clock.
    let mut angle = first_angle;
    let mut spots = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let sweep = v / total * 360.0;
        if sweep <= 0.0 {
            continue;
        }
        let fill = point_fill(group, series, i, host);
        let look = series
            .points
            .get(&i)
            .and_then(|l| l.stroke)
            .or(series.look.stroke);
        let stroke = resolved_stroke(look, border, 0.75);
        let commands = slice(cx, cy, radius, inner, angle, sweep);
        canvas.curve(&commands, fill, stroke);
        if let Some(l) = labels {
            let mid = angle + sweep / 2.0;
            let distance = if outside {
                radius + measure.line(&font) * 0.9
            } else if inner > 0.0 {
                (radius + inner) / 2.0
            } else {
                radius * 0.65
            };
            let (x, y) = polar(cx, cy, distance, mid);
            let text = label_text(
                l,
                series,
                series.categories.get(i).map(String::as_str),
                series.values.get(i).copied().flatten().unwrap_or(0.0),
                Some(v / total),
                chart.date1904,
            );
            spots.push((x, y, text));
        }
        angle += sweep;
    }
    for (x, y, text) in spots {
        let w = measure.width(&text, &font) + 4.0;
        let h = measure.height(&text, &font, w);
        canvas.text(
            Rect {
                x: x - w / 2.0,
                y: y - h / 2.0,
                w,
                h,
            },
            "center + horizon",
            &text,
            &font,
            0.0,
        );
    }
}

/// A point at `angle` degrees clockwise from 12 o'clock.
fn polar(cx: f64, cy: f64, r: f64, angle: f64) -> (f64, f64) {
    let t = angle.to_radians();
    (cx + r * t.sin(), cy - r * t.cos())
}

/// The outline of a slice (or a ring segment when `inner` > 0).
fn slice(cx: f64, cy: f64, r: f64, inner: f64, start: f64, sweep: f64) -> Vec<String> {
    let sweep = sweep.min(359.999);
    let mut out = Vec::new();
    let begin = polar(cx, cy, r, start);
    if inner > 0.0 {
        out.push(format!("curve.move({})", point(begin.0, begin.1)));
    } else {
        out.push(format!("curve.move({})", point(cx, cy)));
        out.push(format!("curve.line({})", point(begin.0, begin.1)));
    }
    arc(&mut out, cx, cy, r, start, sweep);
    if inner > 0.0 {
        let end = polar(cx, cy, inner, start + sweep);
        out.push(format!("curve.line({})", point(end.0, end.1)));
        arc(&mut out, cx, cy, inner, start + sweep, -sweep);
    }
    out.push("curve.close(mode: \"straight\")".to_string());
    out
}

/// Cubic Bézier pieces of at most 90° along a circle.
fn arc(out: &mut Vec<String>, cx: f64, cy: f64, r: f64, start: f64, sweep: f64) {
    let pieces = (sweep.abs() / 90.0).ceil().max(1.0) as usize;
    let step = sweep / pieces as f64;
    let k = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    for n in 0..pieces {
        let a = start + step * n as f64;
        let b = a + step;
        let (ta, tb) = (a.to_radians(), b.to_radians());
        let p0 = polar(cx, cy, r, a);
        let p3 = polar(cx, cy, r, b);
        // Tangents of a clockwise angle measured from 12 o'clock.
        let c1 = (p0.0 + k * r * ta.cos(), p0.1 + k * r * ta.sin());
        let c2 = (p3.0 - k * r * tb.cos(), p3.1 - k * r * tb.sin());
        out.push(format!(
            "curve.cubic({}, {}, {})",
            point(c1.0, c1.1),
            point(c2.0, c2.1),
            point(p3.0, p3.1)
        ));
    }
}
