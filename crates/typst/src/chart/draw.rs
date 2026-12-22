//! Lays a chart out in its box and draws it as Typst markup: the chart
//! area, the title, the legend, then the plot (pies in `pie.rs`), with
//! positions computed here from font metrics, in points from the box's
//! top-left corner.

use super::axes::axes_chart;
use super::canvas::{Canvas, Measure, Pen, Rect, point, stroke_markup};
use super::legend::{legend_box, legend_entries};
use super::read::{Chart, Fill, Group, Kind, Labels, Look, MarkerShape, Series, Stroke, TextStyle};
use super::{Host, automatic, scheme};
use crate::drawingml::Paint;
use crate::markup::pt;
use crate::sheet::numfmt;

/// The whole chart: a box of `width` × `height` points.
pub fn chart(chart: &Chart, width: f64, height: f64, host: &Host<'_>) -> String {
    let measure = Measure { host };
    let mut canvas = Canvas { out: String::new() };
    let base = chart.text.clone();
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
    };
    area(&mut canvas, bounds, &chart.area, host);
    let pad = (width.min(height) * 0.04).clamp(3.0, 10.0);
    let mut free = Rect {
        x: pad,
        y: pad,
        w: (width - 2.0 * pad).max(1.0),
        h: (height - 2.0 * pad).max(1.0),
    };

    if let Some(title) = &chart.title {
        let style = base
            .with(&TextStyle {
                size: Some(base.size.unwrap_or(host.size) * 1.2),
                bold: Some(true),
                ..TextStyle::default()
            })
            .with(&title.style);
        let font = measure.font(&style);
        let h = measure.height(&title.text, &font, free.w);
        canvas.text(Rect { h, ..free }, "center + top", &title.text, &font, 0.0);
        let used = h + measure.line(&font) * 0.4;
        free.y += used;
        free.h = (free.h - used).max(1.0);
    }

    let entries = legend_entries(chart, host);
    if let Some(legend) = chart.legend.as_ref().filter(|_| !entries.is_empty()) {
        let font = measure.font(&base.with(&legend.text));
        free = legend_box(
            &mut canvas,
            &measure,
            free,
            &legend.position,
            &entries,
            &font,
        );
    }

    let plot = match chart.plot_layout {
        Some(l) => Rect {
            x: l.x * width,
            y: l.y * height,
            w: l.w * width,
            h: l.h * height,
        },
        None => free,
    };
    let inner = chart.plot_layout.is_some_and(|l| l.inner);
    match chart.groups.first() {
        Some(group) if matches!(group.kind, Kind::Pie { .. }) => {
            super::pie::draw(&mut canvas, &measure, chart, group, plot, &base);
        }
        Some(group) if matches!(group.kind, Kind::Radar { .. }) => {
            super::radar::draw(&mut canvas, &measure, chart, group, plot, &base);
        }
        _ => axes_chart(&mut canvas, &measure, chart, plot, inner, &base),
    }

    format!(
        "box(width: {}, height: {}, clip: true)[#set par(leading: 0.15em, justify: false, first-line-indent: 0pt, hanging-indent: 0pt, spacing: 0pt); #set text(top-edge: \"ascender\", bottom-edge: \"descender\", hyphenate: false); {}]",
        pt(width),
        pt(height),
        canvas.out
    )
}

/// The chart area's fill and border.
pub(super) fn area(canvas: &mut Canvas, r: Rect, look: &Look, host: &Host<'_>) {
    let fill = match look.fill {
        Some(Fill::Solid(p)) => Some(p),
        _ => None,
    };
    let stroke = resolved_stroke(look.stroke, Paint::solid(scheme(host.palette, "tx1")), 0.75)
        .filter(|_| look.stroke.is_some());
    let inset = stroke.map_or(0.0, |s| s.1 / 2.0);
    canvas.rect(
        Rect {
            x: r.x + inset,
            y: r.y + inset,
            w: r.w - 2.0 * inset,
            h: r.h - 2.0 * inset,
        },
        fill,
        stroke,
    );
}

/// An outline's paint, width and dash, `automatic` filling in its colour;
/// `None` for no line.
pub(super) fn resolved_stroke(stroke: Option<Stroke>, automatic: Paint, width: f64) -> Option<Pen> {
    match stroke {
        Some(s) if s.hidden => None,
        Some(s) => Some((
            s.paint.unwrap_or(automatic),
            s.width.unwrap_or(width),
            s.dashed,
        )),
        None => Some((automatic, width, false)),
    }
}

/// A data marker centred on `(x, y)`.
pub(super) fn marker(
    canvas: &mut Canvas,
    x: f64,
    y: f64,
    size: f64,
    shape: MarkerShape,
    fill: Option<Paint>,
    stroke: Option<Pen>,
) {
    let r = size / 2.0;
    let commands: Vec<String> = match shape {
        MarkerShape::None => return,
        MarkerShape::Circle => {
            canvas.out.push_str(&format!(
                "#place(top + left, dx: {}, dy: {}, circle(radius: {}, fill: {}, stroke: {}))",
                pt(x - r),
                pt(y - r),
                pt(r),
                fill.map_or("none".to_string(), Paint::markup),
                stroke_markup(stroke),
            ));
            return;
        }
        MarkerShape::Square => vec![
            (x - r, y - r),
            (x + r, y - r),
            (x + r, y + r),
            (x - r, y + r),
        ],
        MarkerShape::Diamond => vec![(x, y - r), (x + r, y), (x, y + r), (x - r, y)],
        MarkerShape::Triangle => vec![(x, y - r), (x + r, y + r), (x - r, y + r)],
    }
    .into_iter()
    .enumerate()
    .map(|(i, (px, py))| {
        if i == 0 {
            format!("curve.move({})", point(px, py))
        } else {
            format!("curve.line({})", point(px, py))
        }
    })
    .chain(std::iter::once(
        "curve.close(mode: \"straight\")".to_string(),
    ))
    .collect();
    canvas.curve(&commands, fill, stroke);
}

/// A series' automatic colour.
pub(super) fn series_colour(group: &Group, series: &Series, host: &Host<'_>) -> Paint {
    let _ = group;
    automatic(host.palette, series.index)
}

/// A series' own outline, drawn in `colour` unless it names one; `None`
/// when it sets none, as bars, areas and filled shapes draw none then.
pub(super) fn series_outline(series: &Series, colour: Paint) -> Option<Pen> {
    series
        .look
        .stroke
        .and_then(|s| resolved_stroke(Some(s), colour, 0.75))
}

/// A series' fill: its own, else `colour`; `None` when it has none.
pub(super) fn series_fill(series: &Series, colour: Paint) -> Option<Paint> {
    match series.look.fill {
        Some(Fill::None) => None,
        Some(Fill::Solid(p)) => Some(p),
        None => Some(colour),
    }
}

/// The fill of point `i`: its `c:dPt`, else the series' (varied by point
/// when the group asks).
pub(super) fn point_fill(
    group: &Group,
    series: &Series,
    i: usize,
    host: &Host<'_>,
) -> Option<Paint> {
    if let Some(look) = series.points.get(&i) {
        match look.fill {
            Some(Fill::Solid(p)) => return Some(p),
            Some(Fill::None) => return None,
            None => {}
        }
    }
    if group.vary || matches!(group.kind, Kind::Pie { .. }) && series.look.fill.is_none() {
        return Some(automatic(host.palette, i));
    }
    series_fill(series, series_colour(group, series, host))
}

/// Text of a data label for `value` (share `percent` of a pie).
pub(super) fn label_text(
    labels: &Labels,
    series: &Series,
    category: Option<&str>,
    value: f64,
    percent: Option<f64>,
    date1904: bool,
) -> String {
    let mut parts = Vec::new();
    if labels.series {
        parts.push(series.name.clone());
    }
    if labels.category
        && let Some(c) = category
    {
        parts.push(c.to_string());
    }
    if labels.value {
        let code = labels.format.as_deref().unwrap_or(&series.format);
        parts.push(format_number(value, code, date1904));
    }
    if labels.percent
        && let Some(p) = percent
    {
        let code = labels
            .format
            .as_deref()
            .filter(|f| f.contains('%'))
            .unwrap_or("0%");
        parts.push(format_number(p, code, date1904));
    }
    parts.join(", ")
}

pub(super) fn format_number(value: f64, code: &str, date1904: bool) -> String {
    if code.is_empty() || code.eq_ignore_ascii_case("General") {
        return numfmt::general(value);
    }
    numfmt::number(value, code, date1904)
        .map(|s| s.text)
        .unwrap_or_else(|_| numfmt::general(value))
}

/// The data labels of a series: its own, else its group's.
pub(super) fn series_labels<'c>(group: &'c Group, series: &'c Series) -> Option<&'c Labels> {
    series
        .labels
        .as_ref()
        .or(group.labels.as_ref())
        .filter(|l| l.any())
}
