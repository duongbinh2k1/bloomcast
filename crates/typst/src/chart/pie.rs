//! Pies and doughnuts: slices from the first angle clockwise, arcs drawn
//! as cubic Béziers, slices pulled out by their explosion, labels inside
//! the slice (or outside when asked). A 3-D pie is the same pie squashed
//! by its tilt into an ellipse, standing on the wall its front half shows.

use super::canvas::{Canvas, Font, Measure, Pen, Rect, point};
use super::draw::{label_text, point_fill, resolved_stroke, series_labels};
use super::read::{Chart, Group, Kind, Labels, Series, TextStyle};
use super::{scheme, shade};
use crate::drawingml::Paint;

/// A slice as drawn: from `start` through `sweep` degrees clockwise from
/// 12 o'clock, on the rim moved out by its explosion.
struct Slice {
    index: usize,
    start: f64,
    sweep: f64,
    rim: Oval,
    fill: Option<Paint>,
    stroke: Option<Pen>,
}

/// The first series of the pie `group`, with its data labels.
pub(super) fn draw(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    group: &Group,
    plot: Rect,
    base: &TextStyle,
) {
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
    // A 3-D pie: `ky` squashes it, `wall` is its thickness per radius.
    let (ky, wall) = chart.depth.map_or((1.0, 0.0), |view| {
        let tilt = view.tilt.to_radians();
        (tilt.sin().max(0.1), 0.2 * tilt.cos())
    });
    // Exploded slices pull out of the circle the pie fits in.
    let widest = (0..values.len())
        .map(|i| exploded(series, i))
        .fold(0.0, f64::max);
    let fit = ((plot.w / 2.0).min(plot.h / (2.0 * ky + wall)) - margin).max(1.0);
    let radius = fit / (1.0 + widest);
    let thickness = radius * wall;
    let rim = Oval {
        cx: plot.x + plot.w / 2.0,
        cy: plot.y + plot.h / 2.0 - thickness / 2.0,
        r: radius,
        ky,
    };
    let slices = slices(group, series, &values, first_angle, rim, measure);
    // Walls first: every top lies over them.
    for s in &slices {
        if thickness > 0.0 {
            for (from, to) in front(s.start, s.sweep) {
                let wall = side(s.rim, thickness, from, to);
                canvas.curve(&wall, shade(s.fill, 0.75), s.stroke);
            }
        }
    }
    for s in &slices {
        canvas.curve(
            &slice(s.rim, radius * hole, s.start, s.sweep),
            s.fill,
            s.stroke,
        );
    }
    if let Some(l) = labels {
        let text = Labelling {
            labels: l,
            series,
            font: &font,
            total,
            date1904: chart.date1904,
        };
        let distance = if outside {
            radius + measure.line(&font) * 0.9
        } else if hole > 0.0 {
            radius * (1.0 + hole) / 2.0
        } else {
            radius * 0.65
        };
        for s in &slices {
            let at = Oval {
                r: distance,
                ..s.rim
            }
            .at(s.start + s.sweep / 2.0);
            text.place(canvas, measure, s.index, at);
        }
    }
}

/// How far point `i` is pulled out, as a share of the radius.
fn exploded(series: &Series, i: usize) -> f64 {
    series
        .explosions
        .get(&i)
        .copied()
        .unwrap_or(series.explosion)
}

/// The slices of `values` (their sizes) from `first_angle`, each on `rim`
/// moved out by its explosion.
fn slices(
    group: &Group,
    series: &Series,
    values: &[f64],
    first_angle: f64,
    rim: Oval,
    measure: &Measure<'_, '_>,
) -> Vec<Slice> {
    let total: f64 = values.iter().sum();
    let border = Paint::solid(scheme(measure.host.palette, "bg1"));
    let mut slices = Vec::new();
    let mut start = first_angle;
    for (index, v) in values.iter().enumerate() {
        let sweep = v / total * 360.0;
        if sweep <= 0.0 {
            continue;
        }
        let look = series
            .points
            .get(&index)
            .and_then(|l| l.stroke)
            .or(series.look.stroke);
        let shift = Oval {
            r: rim.r * exploded(series, index),
            ..rim
        };
        let (cx, cy) = shift.at(start + sweep / 2.0);
        slices.push(Slice {
            index,
            start,
            sweep,
            rim: Oval { cx, cy, ..rim },
            fill: point_fill(group, series, index, measure.host),
            stroke: resolved_stroke(look, border, 0.75),
        });
        start += sweep;
    }
    slices
}

/// What a slice's data label shows, and in which font.
struct Labelling<'l> {
    labels: &'l Labels,
    series: &'l Series,
    font: &'l Font,
    total: f64,
    date1904: bool,
}

impl Labelling<'_> {
    /// The label of point `i`, centred on `at`.
    fn place(&self, canvas: &mut Canvas, measure: &Measure<'_, '_>, i: usize, at: (f64, f64)) {
        let value = self.series.values.get(i).copied().flatten().unwrap_or(0.0);
        let text = label_text(
            self.labels,
            self.series,
            self.series.categories.get(i).map(String::as_str),
            value,
            Some(value.abs() / self.total),
            self.date1904,
        );
        let w = measure.width(&text, self.font) + 4.0;
        let h = measure.height(&text, self.font, w);
        let r = Rect {
            x: at.0 - w / 2.0,
            y: at.1 - h / 2.0,
            w,
            h,
        };
        canvas.text(r, "center + horizon", &text, self.font, 0.0);
    }
}

/// A circle of radius `r` about `(cx, cy)`, squashed vertically by `ky`.
#[derive(Debug, Clone, Copy)]
struct Oval {
    cx: f64,
    cy: f64,
    r: f64,
    ky: f64,
}

impl Oval {
    /// The point at `angle` degrees clockwise from 12 o'clock.
    fn at(&self, angle: f64) -> (f64, f64) {
        let t = angle.to_radians();
        (
            self.cx + self.r * t.sin(),
            self.cy - self.r * self.ky * t.cos(),
        )
    }

    /// Cubic Bézier pieces of at most 90° along the oval from `start`
    /// (an affine image of a circle's Béziers is the ellipse's).
    fn arc(&self, out: &mut Vec<String>, start: f64, sweep: f64) {
        let pieces = (sweep.abs() / 90.0).ceil().max(1.0) as usize;
        let step = sweep / pieces as f64;
        let k = 4.0 / 3.0 * (step.to_radians() / 4.0).tan() * self.r;
        for n in 0..pieces {
            let a = start + step * n as f64;
            let b = a + step;
            let (ta, tb) = (a.to_radians(), b.to_radians());
            let p0 = self.at(a);
            let p3 = self.at(b);
            // Tangents of a clockwise angle measured from 12 o'clock.
            let c1 = (p0.0 + k * ta.cos(), p0.1 + k * self.ky * ta.sin());
            let c2 = (p3.0 - k * tb.cos(), p3.1 - k * self.ky * tb.sin());
            out.push(format!(
                "curve.cubic({}, {}, {})",
                point(c1.0, c1.1),
                point(c2.0, c2.1),
                point(p3.0, p3.1)
            ));
        }
    }
}

/// The outline of a slice (or a ring segment when `inner` > 0).
fn slice(rim: Oval, inner: f64, start: f64, sweep: f64) -> Vec<String> {
    let sweep = sweep.min(359.999);
    let begin = rim.at(start);
    let mut out = Vec::new();
    if inner > 0.0 {
        out.push(format!("curve.move({})", point(begin.0, begin.1)));
    } else {
        out.push(format!("curve.move({})", point(rim.cx, rim.cy)));
        out.push(format!("curve.line({})", point(begin.0, begin.1)));
    }
    rim.arc(&mut out, start, sweep);
    if inner > 0.0 {
        let hole = Oval { r: inner, ..rim };
        let end = hole.at(start + sweep);
        out.push(format!("curve.line({})", point(end.0, end.1)));
        hole.arc(&mut out, start + sweep, -sweep);
    }
    out.push("curve.close(mode: \"straight\")".to_string());
    out
}

/// The parts of a slice from `start` through `sweep` degrees on the
/// pie's front half (90° to 270°), where its wall shows.
fn front(start: f64, sweep: f64) -> Vec<(f64, f64)> {
    let end = start + sweep;
    let first = ((start - 270.0) / 360.0).floor() as i64;
    let last = ((end - 90.0) / 360.0).ceil() as i64;
    (first..=last)
        .filter_map(|turn| {
            let offset = turn as f64 * 360.0;
            let (from, to) = (start.max(90.0 + offset), end.min(270.0 + offset));
            (to > from).then_some((from, to))
        })
        .collect()
}

/// The wall below the rim from `from` to `to` degrees, `depth` deep.
fn side(rim: Oval, depth: f64, from: f64, to: f64) -> Vec<String> {
    let base = Oval {
        cy: rim.cy + depth,
        ..rim
    };
    let (begin, end) = (rim.at(from), base.at(to));
    let mut out = vec![format!("curve.move({})", point(begin.0, begin.1))];
    rim.arc(&mut out, from, to - from);
    out.push(format!("curve.line({})", point(end.0, end.1)));
    base.arc(&mut out, to, from - to);
    out.push("curve.close(mode: \"straight\")".to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::front;

    #[test]
    fn walls_show_only_on_the_front_half() {
        // Wholly behind, wholly in front, and across both edges.
        assert!(front(-45.0, 90.0).is_empty());
        assert_eq!(front(120.0, 60.0), vec![(120.0, 180.0)]);
        assert_eq!(front(0.0, 360.0), vec![(90.0, 270.0)]);
        // Past a full turn: the slice from 300° to 480° meets 450°–630°.
        assert_eq!(front(300.0, 180.0), vec![(450.0, 480.0)]);
    }
}
