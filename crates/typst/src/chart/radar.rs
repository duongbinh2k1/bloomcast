//! Radar charts: one spoke per category clockwise from 12 o'clock, the
//! value axis along the spokes with a ring at each tick, the category
//! names past the spokes' ends and the series as closed lines (or filled
//! shapes, which take a missing value as zero) through their values.

use super::canvas::{Canvas, Measure, Rect, straight};
use super::draw::{resolved_stroke, series_colour, series_fill, series_outline};
use super::grey;
use super::read::{Chart, Group, Kind, TextStyle};
use super::series::{Context, Layers, trace};
use super::ticks::{AUTOMATIC_AXIS, Categories, Ticks};
use crate::drawingml::Paint;

/// Where the spokes run.
struct Spokes {
    cx: f64,
    cy: f64,
    radius: f64,
    count: usize,
}

impl Spokes {
    /// The unit vector of spoke `i`, clockwise from 12 o'clock.
    fn direction(&self, i: usize) -> (f64, f64) {
        let t = (i as f64 / self.count as f64 * 360.0).to_radians();
        (t.sin(), -t.cos())
    }

    /// The point `share` of the way along spoke `i`.
    fn at(&self, i: usize, share: f64) -> (f64, f64) {
        let (dx, dy) = self.direction(i);
        let r = self.radius * share;
        (self.cx + dx * r, self.cy + dy * r)
    }
}

/// The radar `group` in `plot`.
pub(super) fn draw(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    group: &Group,
    plot: Rect,
    base: &TextStyle,
) {
    let categories = Categories::of(std::iter::once(group));
    let value_axis = chart.value_axis.as_ref().unwrap_or(&AUTOMATIC_AXIS);
    let category_axis = chart.category_axis.as_ref().unwrap_or(&AUTOMATIC_AXIS);
    let ticks = Ticks::values(measure, chart, value_axis, &[group], categories.count, base);
    let font = measure.font(&base.with(&category_axis.text));
    let line = measure.line(&font);
    let widest = if category_axis.labelled() {
        categories
            .names
            .iter()
            .map(|c| measure.width(c, &font))
            .fold(0.0, f64::max)
            .min(plot.w / 4.0)
    } else {
        0.0
    };
    let gap = line * 0.4;
    let spokes = Spokes {
        cx: plot.x + plot.w / 2.0,
        cy: plot.y + plot.h / 2.0,
        radius: ((plot.w / 2.0 - widest - gap).min(plot.h / 2.0 - line - gap)).max(1.0),
        count: categories.count,
    };
    let at = |i: usize, value: f64| spokes.at(i, ticks.scale.at(value).clamp(0.0, 1.05));
    web(canvas, measure, chart, &spokes, &ticks, &at);
    if category_axis.labelled() {
        for (i, name) in categories.names.iter().enumerate().take(spokes.count) {
            let w = measure.width(name, &font).min(widest) + 2.0;
            let h = measure.height(name, &font, w);
            let (dx, dy) = spokes.direction(i);
            let (x, y) = spokes.at(i, 1.0);
            // Past the spoke's end, by half the label's extent that way.
            let reach = gap + (w / 2.0 * dx.abs()).max(h / 2.0 * dy.abs());
            let r = Rect {
                x: x + dx * reach - w / 2.0,
                y: y + dy * reach - h / 2.0,
                w,
                h,
            };
            canvas.text(r, "center + horizon", name, &font, 0.0);
        }
    }
    let context = Context {
        measure,
        chart,
        base,
    };
    series(canvas, &context, group, &at);
}

/// The rings at each tick, the spokes and the value labels up the first.
fn web(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    spokes: &Spokes,
    ticks: &Ticks<'_>,
    at: &dyn Fn(usize, f64) -> (f64, f64),
) {
    let colour = Paint::solid(grey(measure.host, 0.85));
    if let Some(look) = &ticks.axis.gridlines
        && let Some(stroke) = resolved_stroke(look.stroke, colour, 0.75)
    {
        for tick in &ticks.ticks {
            let ring: Vec<(f64, f64)> = (0..spokes.count).map(|i| at(i, *tick)).collect();
            canvas.curve(&straight(&ring, true), None, Some(stroke));
        }
    }
    let category_axis = chart.category_axis.as_ref().unwrap_or(&AUTOMATIC_AXIS);
    let spoke = category_axis
        .gridlines
        .as_ref()
        .and_then(|l| l.stroke)
        .or(category_axis.line.stroke);
    if !category_axis.deleted
        && let Some(stroke) = resolved_stroke(spoke, colour, 0.75)
    {
        for i in 0..spokes.count {
            canvas.line((spokes.cx, spokes.cy), spokes.at(i, 1.0), stroke);
        }
    }
    if ticks.shown {
        let h = measure.line(&ticks.font);
        for (tick, label) in ticks.ticks.iter().zip(&ticks.labels) {
            let w = measure.width(label, &ticks.font) + 2.0;
            let (x, y) = at(0, *tick);
            let r = Rect {
                x: x - w - 2.0,
                y: y - h / 2.0,
                w,
                h,
            };
            canvas.text(r, "right + horizon", label, &ticks.font, 0.0);
        }
    }
}

/// The series: filled shapes, or closed lines with their markers.
fn series(
    canvas: &mut Canvas,
    context: &Context<'_, '_, '_, '_>,
    group: &Group,
    at: &dyn Fn(usize, f64) -> (f64, f64),
) {
    let filled = matches!(group.kind, Kind::Radar { filled: true });
    let mut layers = Layers::default();
    for series in &group.series {
        if filled {
            let shape: Vec<(f64, f64)> = series
                .values
                .iter()
                .enumerate()
                .map(|(i, v)| at(i, v.unwrap_or(0.0)))
                .collect();
            let colour = series_colour(group, series, context.measure.host);
            let fill = series_fill(series, colour);
            let stroke = series_outline(series, colour);
            layers.shapes.curve(&straight(&shape, true), fill, stroke);
        } else {
            let points: Vec<Option<(f64, f64)>> = series
                .values
                .iter()
                .enumerate()
                .map(|(i, v)| v.map(|v| at(i, v)))
                .collect();
            trace(&mut layers, context, group, series, &points, true);
        }
    }
    canvas.out.push_str(&layers.shapes.out);
    canvas.out.push_str(&layers.labels.out);
}
