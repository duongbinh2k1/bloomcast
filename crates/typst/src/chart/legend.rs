//! The legend: one entry per series (or per point of a pie).

use super::Host;
use super::canvas::{Canvas, Font, Measure, Rect};
use super::draw::*;
use super::read::{Chart, Kind, MarkerShape};
use crate::slides::colour::Paint;

/// A legend entry: its text and the key drawn before it.
pub(super) struct Entry {
    pub text: String,
    pub fill: Option<Paint>,
    pub line: Option<(Paint, f64, bool)>,
    pub marker: bool,
}

pub(super) fn legend_entries(chart: &Chart, host: &Host<'_>) -> Vec<Entry> {
    let hidden = chart
        .legend
        .as_ref()
        .map(|l| l.hidden.clone())
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut index = 0;
    for group in &chart.groups {
        // Pies (and single-series groups with varied colours) list points.
        let by_point =
            matches!(group.kind, Kind::Pie { .. }) || group.vary && group.series.len() == 1;
        if by_point {
            if let Some(series) = group.series.first() {
                let count = series.values.len().max(series.categories.len());
                for i in 0..count {
                    if !hidden.contains(&index) {
                        let paint = point_fill(group, series, i, host);
                        out.push(Entry {
                            text: series
                                .categories
                                .get(i)
                                .cloned()
                                .unwrap_or_else(|| (i + 1).to_string()),
                            fill: paint,
                            line: None,
                            marker: false,
                        });
                    }
                    index += 1;
                }
            }
            continue;
        }
        for series in &group.series {
            if !hidden.contains(&index) {
                let colour = series_colour(group, series, host);
                let entry = match group.kind {
                    Kind::Line => Entry {
                        text: series.name.clone(),
                        fill: None,
                        line: resolved_stroke(series.look.stroke, colour, 2.25),
                        marker: group.markers
                            && series.marker.is_none_or(|m| m.shape != MarkerShape::None),
                    },
                    _ => Entry {
                        text: series.name.clone(),
                        fill: series_fill(series, colour),
                        line: None,
                        marker: false,
                    },
                };
                out.push(entry);
            }
            index += 1;
        }
    }
    out
}

/// Draws the legend at `position` inside `free`; returns what is left.
pub(super) fn legend_box(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    free: Rect,
    position: &str,
    entries: &[Entry],
    font: &Font,
) -> Rect {
    let line = measure.line(font);
    let key = font.size * 0.7;
    let gap = font.size * 0.4;
    let widths: Vec<f64> = entries
        .iter()
        .map(|e| key + gap + measure.width(&e.text, font))
        .collect();
    match position {
        "t" | "b" => {
            // Rows of entries, centred.
            let spacing = font.size;
            let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
            let mut used = 0.0;
            for (i, w) in widths.iter().enumerate() {
                let row = rows.last_mut().expect("a row");
                if !row.is_empty() && used + spacing + w > free.w {
                    rows.push(vec![i]);
                    used = *w;
                } else {
                    used += if row.is_empty() { *w } else { spacing + w };
                    row.push(i);
                }
            }
            let height = rows.len() as f64 * line * 1.2;
            let top = if position == "t" {
                free.y
            } else {
                free.y + free.h - height
            };
            for (r, row) in rows.iter().enumerate() {
                let total: f64 = row.iter().map(|i| widths[*i]).sum::<f64>()
                    + spacing * (row.len() as f64 - 1.0);
                let mut x = free.x + (free.w - total).max(0.0) / 2.0;
                let y = top + r as f64 * line * 1.2;
                for i in row {
                    entry(canvas, &entries[*i], x, y, widths[*i], line, key, gap, font);
                    x += widths[*i] + spacing;
                }
            }
            let used = height + line * 0.5;
            if position == "t" {
                Rect {
                    y: free.y + used,
                    h: (free.h - used).max(1.0),
                    ..free
                }
            } else {
                Rect {
                    h: (free.h - used).max(1.0),
                    ..free
                }
            }
        }
        _ => {
            // A column at the side, centred vertically ("tr": at the top).
            let width = widths
                .iter()
                .fold(0.0, |a: f64, b| a.max(*b))
                .min(free.w * 0.45);
            let height = entries.len() as f64 * line * 1.25;
            let x = if position == "l" {
                free.x
            } else {
                free.x + free.w - width
            };
            let top = if position == "tr" {
                free.y
            } else {
                free.y + (free.h - height).max(0.0) / 2.0
            };
            for (i, e) in entries.iter().enumerate() {
                entry(
                    canvas,
                    e,
                    x,
                    top + i as f64 * line * 1.25,
                    width,
                    line,
                    key,
                    gap,
                    font,
                );
            }
            let used = width + font.size;
            if position == "l" {
                Rect {
                    x: free.x + used,
                    w: (free.w - used).max(1.0),
                    ..free
                }
            } else {
                Rect {
                    w: (free.w - used).max(1.0),
                    ..free
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn entry(
    canvas: &mut Canvas,
    e: &Entry,
    x: f64,
    y: f64,
    width: f64,
    line: f64,
    key: f64,
    gap: f64,
    font: &Font,
) {
    let middle = y + line / 2.0;
    if let Some(stroke) = e.line {
        canvas.line(
            (x, middle),
            (x + key, middle),
            (stroke.0, stroke.1.min(3.0), stroke.2),
        );
        if e.marker {
            marker(
                canvas,
                x + key / 2.0,
                middle,
                key * 0.55,
                MarkerShape::Circle,
                Some(stroke.0),
                None,
            );
        }
    } else if e.fill.is_some() {
        canvas.rect(
            Rect {
                x,
                y: middle - key / 2.0,
                w: key,
                h: key,
            },
            e.fill,
            None,
        );
    }
    canvas.text(
        Rect {
            x: x + key + gap,
            y,
            w: (width - key - gap).max(1.0) + 1.0,
            h: line,
        },
        "left + horizon",
        &e.text,
        font,
        0.0,
    );
}
