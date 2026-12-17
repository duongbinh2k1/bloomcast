//! The series of a chart with axes: bars, lines and areas, and their
//! data labels.

use super::axes::{Map, shares, spans};
use super::canvas::{Canvas, Measure, Rect, point};
use super::draw::*;
use super::read::{Chart, Fill, Group, Grouping, MarkerShape, Series, TextStyle};

#[allow(clippy::too_many_arguments)]
pub(super) fn bars(
    canvas: &mut Canvas,
    labels: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    group: &Group,
    map: &Map,
    gap: f64,
    overlap: f64,
    base: &TextStyle,
) {
    let host = measure.host;
    let count = map.count;
    let values = shares(group, count);
    let spans = spans(group, &values, count);
    let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
    let k = if stacked {
        1.0
    } else {
        group.series.len().max(1) as f64
    };
    let overlap = if stacked {
        1.0
    } else {
        (overlap / 100.0).clamp(-1.0, 1.0)
    };
    let gap = (gap / 100.0).clamp(0.0, 5.0);
    let slot = map.slot();
    let bar = slot / (k - (k - 1.0) * overlap + gap);
    let step = bar * (1.0 - overlap);
    let cluster = bar + step * (k - 1.0);
    for (n, series) in group.series.iter().enumerate() {
        let colour = series_colour(group, series, host);
        let auto_line = series.look.stroke.map(|_| colour);
        let series_labels = series_labels(group, series);
        for (i, span) in spans[n].iter().enumerate() {
            let Some((from, to)) = *span else {
                continue;
            };
            let start = map.category(i, false)
                + (slot - cluster) / 2.0
                + if stacked { 0.0 } else { step * n as f64 };
            let (a, b) = (map.value(from), map.value(to));
            let (lo, hi) = (a.min(b), a.max(b));
            let r = if map.horizontal {
                Rect {
                    x: lo,
                    y: start,
                    w: hi - lo,
                    h: bar,
                }
            } else {
                Rect {
                    x: start,
                    y: lo,
                    w: bar,
                    h: hi - lo,
                }
            };
            let fill = point_fill(group, series, i, host);
            let stroke = series
                .points
                .get(&i)
                .and_then(|l| l.stroke)
                .or(series.look.stroke)
                .and_then(|s| resolved_stroke(Some(s), auto_line.unwrap_or(colour), 0.75));
            canvas.rect(r, fill, stroke);
            if let Some(l) = series_labels {
                let raw = series.values.get(i).copied().flatten().unwrap_or(to - from);
                let text = label_text(
                    l,
                    series,
                    series_category(series, i),
                    raw,
                    group.grouping.eq(&Grouping::Percent).then_some(to - from),
                    chart.date1904,
                );
                let font = measure.font(&base.with(&l.text));
                let inside =
                    stacked || matches!(l.position.as_deref(), Some("ctr" | "inEnd" | "inBase"));
                let w = measure.width(&text, &font) + 4.0;
                let h = measure.line(&font);
                let negative = to < from;
                let spot = if map.horizontal {
                    let x = if inside {
                        r.x + r.w / 2.0 - w / 2.0
                    } else if negative != map.reversed_values {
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
                    } else if negative != map.reversed_values {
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
                labels.text(spot, "center + horizon", &text, &font, 0.0);
            }
        }
    }
}

pub(super) fn series_category(series: &Series, i: usize) -> Option<&str> {
    series.categories.get(i).map(String::as_str)
}

/// The points of a line or area series (`None` at gaps).
pub(super) fn line_points(map: &Map, spans: &[Option<(f64, f64)>]) -> Vec<Option<(f64, f64)>> {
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

pub(super) fn lines(
    canvas: &mut Canvas,
    labels: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    group: &Group,
    map: &Map,
    base: &TextStyle,
) {
    let host = measure.host;
    let values = shares(group, map.count);
    let spans = spans(group, &values, map.count);
    for (n, series) in group.series.iter().enumerate() {
        let colour = series_colour(group, series, host);
        let points = line_points(map, &spans[n]);
        if let Some(stroke) = resolved_stroke(series.look.stroke, colour, 2.25) {
            // One curve per run of points without gaps.
            for run in points.split(|p| p.is_none()) {
                let run: Vec<(f64, f64)> = run.iter().flatten().copied().collect();
                if run.len() < 2 {
                    continue;
                }
                let commands = if series.smooth {
                    smooth(&run)
                } else {
                    run.iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let verb = if i == 0 { "move" } else { "line" };
                            format!("curve.{verb}({})", point(p.0, p.1))
                        })
                        .collect()
                };
                canvas.curve(&commands, None, Some((stroke.0, stroke.1, stroke.2)));
            }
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
                marker(canvas, *x, *y, size, shape, fill, stroke);
            }
        }
        if let Some(l) = series_labels(group, series) {
            let font = measure.font(&base.with(&l.text));
            let h = measure.line(&font);
            for (i, p) in points.iter().enumerate() {
                let (Some((x, y)), Some(v)) = (p, series.values.get(i).copied().flatten()) else {
                    continue;
                };
                let text = label_text(
                    l,
                    series,
                    series_category(series, i),
                    v,
                    None,
                    chart.date1904,
                );
                let w = measure.width(&text, &font) + 4.0;
                labels.text(
                    Rect {
                        x: x - w / 2.0,
                        y: y - h - 3.0,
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
    }
}

pub(super) fn areas(
    canvas: &mut Canvas,
    labels: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    group: &Group,
    map: &Map,
    base: &TextStyle,
) {
    let host = measure.host;
    let values = shares(group, map.count);
    let spans = spans(group, &values, map.count);
    for (n, series) in group.series.iter().enumerate() {
        let colour = series_colour(group, series, host);
        let fill = series_fill(series, colour);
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
        let upper: Vec<(f64, f64)> = top.iter().flatten().copied().collect();
        let lower: Vec<(f64, f64)> = bottom.iter().flatten().copied().rev().collect();
        if upper.len() >= 2 {
            let commands: Vec<String> = upper
                .iter()
                .chain(&lower)
                .enumerate()
                .map(|(i, p)| {
                    let verb = if i == 0 { "move" } else { "line" };
                    format!("curve.{verb}({})", point(p.0, p.1))
                })
                .chain(std::iter::once(
                    "curve.close(mode: \"straight\")".to_string(),
                ))
                .collect();
            let stroke = series
                .look
                .stroke
                .and_then(|s| resolved_stroke(Some(s), colour, 0.75));
            canvas.curve(&commands, fill, stroke);
        }
        if let Some(l) = series_labels(group, series) {
            let font = measure.font(&base.with(&l.text));
            let h = measure.line(&font);
            for (i, (p, s)) in top.iter().zip(&spans[n]).enumerate() {
                let (Some((x, _)), Some((from, to))) = (p, s) else {
                    continue;
                };
                let Some(v) = series.values.get(i).copied().flatten() else {
                    continue;
                };
                let middle = map.value((from + to) / 2.0);
                let text = label_text(
                    l,
                    series,
                    series_category(series, i),
                    v,
                    None,
                    chart.date1904,
                );
                let w = measure.width(&text, &font) + 4.0;
                labels.text(
                    Rect {
                        x: x - w / 2.0,
                        y: middle - h / 2.0,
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
    }
}

/// A smooth curve through `points` (Catmull-Rom as cubic Béziers).
pub(super) fn smooth(points: &[(f64, f64)]) -> Vec<String> {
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
