//! The series of a chart with axes: bars (boxes in 3-D), lines, areas and
//! scatter points, with their markers and data labels. Lines, scatter
//! points and radars share [`trace`].

use super::canvas::{Canvas, Measure, Pen, Rect, point, straight};
use super::draw::{
    label_text, marker, point_fill, resolved_stroke, series_colour, series_fill, series_labels,
    series_outline,
};
use super::map::Map;
use super::read::{Chart, Fill, Group, Grouping, Labels, MarkerShape, Series, TextStyle};
use super::solid;
use super::stack::{shares, spans};

/// A plot's two layers: the shapes, then the data labels over all of them.
#[derive(Default)]
pub(super) struct Layers {
    pub shapes: Canvas,
    pub labels: Canvas,
}

/// What drawing series takes from the chart.
pub(super) struct Context<'c, 'm, 'h, 'a> {
    pub measure: &'m Measure<'h, 'a>,
    pub chart: &'c Chart,
    pub base: &'c TextStyle,
}

pub(super) fn bars(
    layers: &mut Layers,
    cx: &Context<'_, '_, '_, '_>,
    group: &Group,
    map: &Map,
    gap: f64,
    overlap: f64,
) {
    let host = cx.measure.host;
    let count = map.count;
    let values = shares(group, count);
    let spans = spans(group, &values, count);
    let cluster = Cluster::new(group, map, gap, overlap);
    let mut boxes = Vec::new();
    for (n, series) in group.series.iter().enumerate() {
        let colour = series_colour(group, series, host);
        let labels = series_labels(group, series);
        for (i, span) in spans[n].iter().enumerate() {
            let Some((from, to)) = *span else {
                continue;
            };
            let r = cluster.rect(map, n, i, (from, to));
            let stroke = series
                .points
                .get(&i)
                .and_then(|l| l.stroke)
                .or(series.look.stroke)
                .and_then(|s| resolved_stroke(Some(s), colour, 0.75));
            boxes.push((r, point_fill(group, series, i, host), stroke));
            if let Some(l) = labels {
                let raw = series.values.get(i).copied().flatten().unwrap_or(to - from);
                let share = (group.grouping == Grouping::Percent).then_some(to - from);
                let text = label_text(
                    l,
                    series,
                    series_category(series, i),
                    raw,
                    share,
                    cx.chart.date1904,
                );
                let bar = Bar {
                    r,
                    inside: cluster.stacked
                        || matches!(l.position.as_deref(), Some("ctr" | "inEnd" | "inBase")),
                    negative: to < from,
                };
                bar_label(layers, cx, l, &text, &bar, map);
            }
        }
    }
    match map.depth {
        Some(depth) => solid::boxes(&mut layers.shapes, boxes, depth),
        None => {
            for (r, fill, stroke) in boxes {
                layers.shapes.rect(r, fill, stroke);
            }
        }
    }
}

/// How a group's bars share a category's slot: side by side (`overlap`
/// apart, `gap` around them) or stacked one bar wide.
struct Cluster {
    stacked: bool,
    slot: f64,
    /// A bar's thickness, the step from one series' bar to the next, and
    /// the width of all of them.
    bar: f64,
    step: f64,
    width: f64,
}

impl Cluster {
    fn new(group: &Group, map: &Map, gap: f64, overlap: f64) -> Self {
        let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
        let (k, overlap) = if stacked {
            (1.0, 1.0)
        } else {
            let k = group.series.len().max(1) as f64;
            (k, (overlap / 100.0).clamp(-1.0, 1.0))
        };
        let gap = (gap / 100.0).clamp(0.0, 5.0);
        let slot = map.slot();
        let bar = slot / (k - (k - 1.0) * overlap + gap);
        let step = bar * (1.0 - overlap);
        Cluster {
            stacked,
            slot,
            bar,
            step,
            width: bar + step * (k - 1.0),
        }
    }

    /// Series `n`'s bar at category `i`, from value `span.0` to `span.1`.
    fn rect(&self, map: &Map, n: usize, i: usize, span: (f64, f64)) -> Rect {
        let offset = if self.stacked {
            0.0
        } else {
            self.step * n as f64
        };
        let start = map.category(i, false) + (self.slot - self.width) / 2.0 + offset;
        let (a, b) = (map.value(span.0), map.value(span.1));
        let (lo, hi) = (a.min(b), a.max(b));
        if map.horizontal {
            Rect {
                x: lo,
                y: start,
                w: hi - lo,
                h: self.bar,
            }
        } else {
            Rect {
                x: start,
                y: lo,
                w: self.bar,
                h: hi - lo,
            }
        }
    }
}

/// A drawn bar, as its data label sees it.
struct Bar {
    r: Rect,
    /// The label goes inside the bar rather than past its end.
    inside: bool,
    negative: bool,
}

/// A bar's data label: inside it, or past its end.
fn bar_label(
    layers: &mut Layers,
    cx: &Context<'_, '_, '_, '_>,
    labels: &Labels,
    text: &str,
    bar: &Bar,
    map: &Map,
) {
    let Bar {
        r,
        inside,
        negative,
    } = *bar;
    let font = cx.measure.font(&cx.base.with(&labels.text));
    let w = cx.measure.width(text, &font) + 4.0;
    let h = cx.measure.line(&font);
    let backwards = negative != map.reversed_values;
    let spot = if map.horizontal {
        let x = if inside {
            r.x + r.w / 2.0 - w / 2.0
        } else if backwards {
            r.x - w - 2.0
        } else {
            r.x + r.w + 2.0
        };
        Rect {
            x,
            y: r.y + r.h / 2.0 - h / 2.0,
            w,
            h,
        }
    } else {
        let y = if inside {
            r.y + r.h / 2.0 - h / 2.0
        } else if backwards {
            r.y + r.h + 1.0
        } else {
            r.y - h - 1.0
        };
        Rect {
            x: r.x + r.w / 2.0 - w / 2.0,
            y,
            w,
            h,
        }
    };
    layers
        .labels
        .text(spot, "center + horizon", text, &font, 0.0);
}

pub(super) fn series_category(series: &Series, i: usize) -> Option<&str> {
    series.categories.get(i).map(String::as_str)
}

/// The points of a line or area series (`None` at gaps).
fn line_points(map: &Map, spans: &[Option<(f64, f64)>]) -> Vec<Option<(f64, f64)>> {
    spans
        .iter()
        .enumerate()
        .map(|(i, s)| {
            s.map(|(_, top)| {
                let c = map.category(i, true);
                let v = map.value(top);
                if map.horizontal { (v, c) } else { (c, v) }
            })
        })
        .collect()
}

pub(super) fn lines(layers: &mut Layers, cx: &Context<'_, '_, '_, '_>, group: &Group, map: &Map) {
    let values = shares(group, map.count);
    let spans = spans(group, &values, map.count);
    for (n, series) in group.series.iter().enumerate() {
        let points = line_points(map, &spans[n]);
        trace(layers, cx, group, series, &points, false);
    }
}

/// Scatter series: each point at its x and y value.
pub(super) fn scatter(layers: &mut Layers, cx: &Context<'_, '_, '_, '_>, group: &Group, map: &Map) {
    for series in &group.series {
        let points: Vec<Option<(f64, f64)>> = series
            .values
            .iter()
            .enumerate()
            .map(|(i, y)| {
                let x = match &series.x {
                    Some(xs) => xs.get(i).copied().flatten()?,
                    None => (i + 1) as f64,
                };
                Some((map.x(x)?, map.value((*y)?)))
            })
            .collect();
        trace(layers, cx, group, series, &points, false);
    }
}

/// A series through `points` (`None` at gaps): its line, straight or
/// smooth (`closed` round on a radar), its markers and its data labels.
pub(super) fn trace(
    layers: &mut Layers,
    cx: &Context<'_, '_, '_, '_>,
    group: &Group,
    series: &Series,
    points: &[Option<(f64, f64)>],
    closed: bool,
) {
    let host = cx.measure.host;
    let colour = series_colour(group, series, host);
    if group.joined
        && let Some(stroke) = resolved_stroke(series.look.stroke, colour, 2.25)
    {
        polyline(&mut layers.shapes, points, closed, series.smooth, stroke);
    }
    let shape = series.marker.map_or(MarkerShape::Circle, |m| m.shape);
    if group.markers && shape != MarkerShape::None {
        let size = series.marker.map_or(5.0, |m| m.size);
        let look = series.marker.map(|m| m.look).unwrap_or_default();
        let fill = match look.fill {
            Some(Fill::Solid(p)) => Some(p),
            Some(Fill::None) => None,
            None => Some(colour),
        };
        let stroke = resolved_stroke(look.stroke, colour, 0.75);
        for (x, y) in points.iter().flatten() {
            marker(&mut layers.shapes, *x, *y, size, shape, fill, stroke);
        }
    }
    let Some(l) = series_labels(group, series) else {
        return;
    };
    for (i, p) in points.iter().enumerate() {
        if let (Some(at), Some(value)) = (p, series.values.get(i).copied().flatten()) {
            let datum = Datum {
                index: i,
                value,
                at: *at,
            };
            point_label(layers, cx, l, series, &datum, true);
        }
    }
}

/// A point of a series, as its data label sees it.
struct Datum {
    index: usize,
    value: f64,
    at: (f64, f64),
}

/// A data label centred on `datum.at` (`above` it, for lines and markers).
fn point_label(
    layers: &mut Layers,
    cx: &Context<'_, '_, '_, '_>,
    labels: &Labels,
    series: &Series,
    datum: &Datum,
    above: bool,
) {
    let font = cx.measure.font(&cx.base.with(&labels.text));
    let h = cx.measure.line(&font);
    let category = series_category(series, datum.index);
    let text = label_text(
        labels,
        series,
        category,
        datum.value,
        None,
        cx.chart.date1904,
    );
    let w = cx.measure.width(&text, &font) + 4.0;
    let (x, y) = datum.at;
    let middle = if above { y - h / 2.0 - 3.0 } else { y };
    let r = Rect {
        x: x - w / 2.0,
        y: middle - h / 2.0,
        w,
        h,
    };
    layers.labels.text(r, "center + horizon", &text, &font, 0.0);
}

/// One curve per run of points without gaps; a gapless `closed` series
/// is one closed curve.
fn polyline(
    canvas: &mut Canvas,
    points: &[Option<(f64, f64)>],
    closed: bool,
    smooth: bool,
    stroke: Pen,
) {
    let whole = closed && points.len() > 2 && points.iter().all(Option::is_some);
    for run in points.split(|p| p.is_none()) {
        let mut run: Vec<(f64, f64)> = run.iter().flatten().copied().collect();
        if whole {
            run.push(run[0]);
        }
        if run.len() < 2 {
            continue;
        }
        let commands = if smooth {
            curve_through(&run)
        } else {
            straight(&run, false)
        };
        canvas.curve(&commands, None, Some(stroke));
    }
}

pub(super) fn areas(layers: &mut Layers, cx: &Context<'_, '_, '_, '_>, group: &Group, map: &Map) {
    let host = cx.measure.host;
    let values = shares(group, map.count);
    let spans = spans(group, &values, map.count);
    for (n, series) in group.series.iter().enumerate() {
        let colour = series_colour(group, series, host);
        let top = line_points(map, &spans[n]);
        let bottom: Vec<Option<(f64, f64)>> = spans[n]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                s.map(|(from, _)| {
                    let c = map.category(i, true);
                    let v = map.value(from);
                    if map.horizontal { (v, c) } else { (c, v) }
                })
            })
            .collect();
        let outline: Vec<(f64, f64)> = top
            .iter()
            .flatten()
            .copied()
            .chain(bottom.iter().flatten().copied().rev())
            .collect();
        if top.iter().flatten().count() >= 2 {
            let fill = series_fill(series, colour);
            let stroke = series_outline(series, colour);
            layers.shapes.curve(&straight(&outline, true), fill, stroke);
        }
        let Some(l) = series_labels(group, series) else {
            continue;
        };
        for (i, (p, s)) in top.iter().zip(&spans[n]).enumerate() {
            if let (Some((x, _)), Some((from, to)), Some(value)) =
                (p, s, series.values.get(i).copied().flatten())
            {
                let at = (*x, map.value((from + to) / 2.0));
                let datum = Datum {
                    index: i,
                    value,
                    at,
                };
                point_label(layers, cx, l, series, &datum, false);
            }
        }
    }
}

/// A smooth curve through `points` (Catmull-Rom as cubic Béziers).
fn curve_through(points: &[(f64, f64)]) -> Vec<String> {
    let mut out = vec![format!("curve.move({})", point(points[0].0, points[0].1))];
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(points.len() - 1)];
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        out.push(format!(
            "curve.cubic({}, {}, {})",
            point(c1.0, c1.1),
            point(c2.0, c2.1),
            point(p2.0, p2.1)
        ));
    }
    out
}
