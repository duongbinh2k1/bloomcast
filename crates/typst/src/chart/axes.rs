//! Column, bar, line and area charts: the axes, their scale, gridlines
//! and labels, and the mapping from data to points.

use super::canvas::{Canvas, Measure, Rect};
use super::draw::*;
use super::read::{Axis, Chart, Fill, Group, Grouping, Kind, Look, TextStyle};
use super::scale::{Scale, scale};
use super::series::{areas, bars, lines};
use super::{Host, luminance, scheme};
use crate::slides::colour::Paint;

/// Column, bar, line and area charts on a category and a value axis.
pub(super) fn axes_chart(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    plot: Rect,
    inner: bool,
    base: &TextStyle,
) {
    let host = measure.host;
    let horizontal = chart.groups.iter().any(|g| {
        matches!(
            g.kind,
            Kind::Bar {
                horizontal: true,
                ..
            }
        )
    });
    let count = chart
        .groups
        .iter()
        .flat_map(|g| &g.series)
        .map(|s| s.values.len().max(s.categories.len()))
        .max()
        .unwrap_or(0)
        .max(1);
    let categories: Vec<String> = chart
        .groups
        .iter()
        .flat_map(|g| &g.series)
        .map(|s| s.categories.clone())
        .find(|c| !c.is_empty())
        .unwrap_or_else(|| (1..=count).map(|i| i.to_string()).collect());

    let percent = chart.groups.iter().any(|g| g.grouping == Grouping::Percent);
    let (low, high) = extent(chart, count);
    let empty_axis = Axis {
        deleted: false,
        position: String::new(),
        gridlines: None,
        format: None,
        min: None,
        max: None,
        major: None,
        reversed: false,
        labels: true,
        between: None,
        line: Look::default(),
        text: TextStyle::default(),
        title: None,
    };
    let value_axis = chart.value_axis.as_ref().unwrap_or(&empty_axis);
    let category_axis = chart.category_axis.as_ref().unwrap_or(&empty_axis);
    let s = if percent {
        scale(
            0.0,
            1.0,
            value_axis.min.or(Some(if low < 0.0 { -1.0 } else { 0.0 })),
            value_axis.max.or(Some(1.0)),
            value_axis.major.or(Some(0.1)),
        )
    } else {
        scale(low, high, value_axis.min, value_axis.max, value_axis.major)
    };
    let ticks = s.ticks();
    let value_format = value_axis.format.clone().unwrap_or_else(|| {
        if percent {
            "0%".to_string()
        } else {
            chart
                .groups
                .first()
                .and_then(|g| g.series.first())
                .map(|s| s.format.clone())
                .unwrap_or_else(|| "General".to_string())
        }
    });
    let tick_labels: Vec<String> = ticks
        .iter()
        .map(|t| format_number(*t, &value_format, chart.date1904))
        .collect();
    let value_font = measure.font(&base.with(&value_axis.text));
    let category_font = measure.font(&base.with(&category_axis.text));
    let show_values = !value_axis.deleted && value_axis.labels;
    let show_categories = !category_axis.deleted && category_axis.labels;
    let line = measure.line(&value_font);
    let gap = value_font.size * 0.5;
    let between = value_axis
        .between
        .unwrap_or_else(|| !chart.groups.iter().all(|g| g.kind == Kind::Area));

    // The inner rectangle: the plot less its axis labels and titles.
    let mut area = plot;
    if !inner {
        let value_title = value_axis.title.as_ref().map(|t| {
            let font = measure.font(&base.with(&t.style).with(&TextStyle {
                bold: t.style.bold.or(Some(true)),
                ..TextStyle::default()
            }));
            (t, font)
        });
        let category_title = category_axis.title.as_ref().map(|t| {
            let font = measure.font(&base.with(&t.style).with(&TextStyle {
                bold: t.style.bold.or(Some(true)),
                ..TextStyle::default()
            }));
            (t, font)
        });
        // Titles: the value axis's beside it (turned when vertical), the
        // category axis's below or beside.
        let (left_title, bottom_title) = if horizontal {
            (category_title, value_title)
        } else {
            (value_title, category_title)
        };
        if let Some((t, font)) = &left_title {
            let h = measure.line(font);
            canvas.text(
                Rect {
                    x: area.x + h / 2.0 - area.h / 2.0,
                    y: area.y + area.h / 2.0 - h / 2.0,
                    w: area.h,
                    h,
                },
                "center + horizon",
                &t.text,
                font,
                -90.0,
            );
            area.x += h + gap;
            area.w -= h + gap;
        }
        if let Some((t, font)) = &bottom_title {
            let h = measure.line(font);
            canvas.text(
                Rect {
                    x: area.x,
                    y: area.y + area.h - h,
                    w: area.w,
                    h,
                },
                "center + horizon",
                &t.text,
                font,
                0.0,
            );
            area.h -= h + gap;
        }
        let value_width = if show_values {
            tick_labels
                .iter()
                .map(|l| measure.width(l, &value_font))
                .fold(0.0, f64::max)
        } else {
            0.0
        };
        if horizontal {
            let category_width = if show_categories {
                categories
                    .iter()
                    .map(|c| measure.width(c, &category_font))
                    .fold(0.0, f64::max)
                    .min(area.w * 0.4)
            } else {
                0.0
            };
            area.x += category_width + gap;
            area.w -= category_width + gap;
            if show_values {
                area.h -= line + gap;
                // Room for the last tick label's overhang.
                area.w -= value_width / 2.0;
            }
        } else {
            if show_values {
                area.x += value_width + gap;
                area.w -= value_width + gap;
            }
            if show_categories {
                let slot = area.w / count as f64;
                let lines = categories
                    .iter()
                    .map(|c| (measure.width(c, &category_font) / (slot * 0.95).max(1.0)).ceil())
                    .fold(1.0, f64::max)
                    .min(3.0);
                area.h -= lines * measure.line(&category_font) + gap;
                // Points on the edges: room for half the end labels.
                if !between && count > 1 {
                    let half = |c: Option<&String>| {
                        c.map_or(0.0, |c| measure.width(c, &category_font) / 2.0)
                            .min(area.w / 4.0)
                    };
                    let left = (half(categories.first()) - (area.x - plot.x)).max(0.0);
                    let right = half(categories.get(count - 1));
                    area.x += left;
                    area.w -= left + right;
                }
            }
            // Room for the top tick label's half height.
            area.y += line / 2.0;
            area.h -= line / 2.0;
        }
        area.w = area.w.max(1.0);
        area.h = area.h.max(1.0);
    }

    // Plot area fill and border.
    let plot_fill = match chart.plot.fill {
        Some(Fill::Solid(p)) => Some(p),
        _ => None,
    };
    let plot_stroke = chart
        .plot
        .stroke
        .and_then(|s| resolved_stroke(Some(s), Paint::solid(grey(host, 0.75)), 0.75));
    canvas.rect(area, plot_fill, plot_stroke);

    let map = Map {
        area,
        scale: s,
        horizontal,
        reversed_values: value_axis.reversed,
        // Bars sideways list the first category at the bottom.
        reversed_categories: category_axis.reversed != horizontal,
        count,
        between,
    };

    // Gridlines and tick labels of the value axis.
    let grid_colour = Paint::solid(grey(host, 0.85));
    for (tick, label) in ticks.iter().zip(&tick_labels) {
        let at = map.value(*tick);
        if let Some(look) = &value_axis.gridlines
            && let Some(stroke) = resolved_stroke(look.stroke, grid_colour, 0.75)
        {
            if horizontal {
                canvas.line((at, area.y), (at, area.y + area.h), stroke);
            } else {
                canvas.line((area.x, at), (area.x + area.w, at), stroke);
            }
        }
        if show_values {
            if horizontal {
                let w = measure.width(label, &value_font) + 4.0;
                canvas.text(
                    Rect {
                        x: at - w / 2.0,
                        y: area.y + area.h + gap * 0.6,
                        w,
                        h: line,
                    },
                    "center + top",
                    label,
                    &value_font,
                    0.0,
                );
            } else {
                canvas.text(
                    Rect {
                        x: plot.x,
                        y: at - line / 2.0,
                        w: area.x - plot.x - gap * 0.6,
                        h: line,
                    },
                    "right + horizon",
                    label,
                    &value_font,
                    0.0,
                );
            }
        }
    }

    // Category labels.
    if show_categories {
        let slot = map.slot();
        let rotation = category_axis.text.rotation.unwrap_or(0.0);
        for (i, c) in categories.iter().enumerate().take(count) {
            let centre = map.category(i, true);
            if horizontal {
                let h = measure
                    .height(c, &category_font, area.x - plot.x - gap)
                    .min(slot);
                canvas.text(
                    Rect {
                        x: plot.x,
                        y: centre - h / 2.0,
                        w: (area.x - plot.x - gap * 0.6).max(1.0),
                        h,
                    },
                    "right + horizon",
                    c,
                    &category_font,
                    0.0,
                );
            } else {
                let w = slot * 0.95;
                canvas.text(
                    Rect {
                        x: centre - w / 2.0,
                        y: area.y + area.h + gap * 0.6,
                        w,
                        h: plot.y + plot.h - (area.y + area.h + gap * 0.6),
                    },
                    "center + top",
                    c,
                    &category_font,
                    rotation,
                );
            }
        }
    }

    // Series, areas at the back and lines in front.
    let mut order: Vec<&Group> = chart.groups.iter().collect();
    order.sort_by_key(|g| match g.kind {
        Kind::Area => 0,
        Kind::Bar { .. } => 1,
        _ => 2,
    });
    let mut labels = Canvas { out: String::new() };
    for group in order {
        match group.kind {
            Kind::Bar { gap, overlap, .. } => {
                bars(
                    canvas,
                    &mut labels,
                    measure,
                    chart,
                    group,
                    &map,
                    gap,
                    overlap,
                    base,
                );
            }
            Kind::Line => lines(canvas, &mut labels, measure, chart, group, &map, base),
            Kind::Area => areas(canvas, &mut labels, measure, chart, group, &map, base),
            Kind::Pie { .. } => {}
        }
    }

    // The category axis line, where the value axis crosses zero.
    if !category_axis.deleted {
        let auto = Paint::solid(grey(host, 0.75));
        if let Some(stroke) = resolved_stroke(category_axis.line.stroke, auto, 0.75) {
            let zero = map.value(0.0_f64.clamp(s.min, s.max));
            if horizontal {
                canvas.line((zero, area.y), (zero, area.y + area.h), stroke);
            } else {
                canvas.line((area.x, zero), (area.x + area.w, zero), stroke);
            }
        }
    }
    if !value_axis.deleted
        && let Some(stroke) = value_axis
            .line
            .stroke
            .and_then(|s| resolved_stroke(Some(s), Paint::solid(grey(host, 0.75)), 0.75))
    {
        if horizontal {
            canvas.line(
                (area.x, area.y + area.h),
                (area.x + area.w, area.y + area.h),
                stroke,
            );
        } else {
            canvas.line((area.x, area.y), (area.x, area.y + area.h), stroke);
        }
    }
    canvas.out.push_str(&labels.out);
}

/// `tx1` lightened to `share` (0.85: gridlines, 0.75: axis lines).
pub(super) fn grey(host: &Host<'_>, share: f64) -> crate::sheet::style::Rgb {
    luminance(scheme(host.palette, "tx1"), 1.0 - share, share)
}

/// The lowest and highest values drawn, stacks summed.
pub(super) fn extent(chart: &Chart, count: usize) -> (f64, f64) {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for group in &chart.groups {
        let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
        if stacked {
            for i in 0..count {
                let (mut up, mut down) = (0.0, 0.0);
                for s in &group.series {
                    match s.values.get(i).copied().flatten() {
                        Some(v) if v >= 0.0 => up += v,
                        Some(v) => down += v,
                        None => {}
                    }
                }
                low = low.min(down);
                high = high.max(up);
            }
        } else {
            for v in group.series.iter().flat_map(|s| s.values.iter().flatten()) {
                low = low.min(*v);
                high = high.max(*v);
            }
        }
    }
    if low > high { (0.0, 1.0) } else { (low, high) }
}

/// Data → points.
pub(super) struct Map {
    pub(super) area: Rect,
    pub(super) scale: Scale,
    pub(super) horizontal: bool,
    pub(super) reversed_values: bool,
    pub(super) reversed_categories: bool,
    pub(super) count: usize,
    pub(super) between: bool,
}

impl Map {
    /// The coordinate of `value` along the value axis.
    pub(super) fn value(&self, value: f64) -> f64 {
        let mut t = self.scale.at(value).clamp(-0.05, 1.05);
        if self.reversed_values {
            t = 1.0 - t;
        }
        if self.horizontal {
            self.area.x + t * self.area.w
        } else {
            self.area.y + self.area.h - t * self.area.h
        }
    }

    /// The length of one category along its axis.
    pub(super) fn slot(&self) -> f64 {
        let length = if self.horizontal {
            self.area.h
        } else {
            self.area.w
        };
        if self.between || self.count < 2 {
            length / self.count as f64
        } else {
            length / (self.count - 1) as f64
        }
    }

    /// The coordinate of category `i`: its middle (`centre`) or start.
    pub(super) fn category(&self, i: usize, centre: bool) -> f64 {
        let slot = self.slot();
        let i = if self.reversed_categories {
            self.count - 1 - i.min(self.count - 1)
        } else {
            i
        };
        let offset = if self.between {
            i as f64 * slot + if centre { slot / 2.0 } else { 0.0 }
        } else {
            i as f64 * slot - if centre { 0.0 } else { slot / 2.0 }
        };
        if self.horizontal {
            self.area.y + offset
        } else {
            self.area.x + offset
        }
    }
}

/// Values of a group's series, made shares for a 100% stack.
pub(super) fn shares(group: &Group, count: usize) -> Vec<Vec<Option<f64>>> {
    let values: Vec<Vec<Option<f64>>> = group
        .series
        .iter()
        .map(|s| {
            (0..count)
                .map(|i| s.values.get(i).copied().flatten())
                .collect()
        })
        .collect();
    if group.grouping != Grouping::Percent {
        return values;
    }
    let totals: Vec<f64> = (0..count)
        .map(|i| values.iter().filter_map(|v| v[i]).map(f64::abs).sum())
        .collect();
    values
        .into_iter()
        .map(|v| {
            v.into_iter()
                .enumerate()
                .map(|(i, x)| x.map(|x| if totals[i] > 0.0 { x / totals[i] } else { 0.0 }))
                .collect()
        })
        .collect()
}

/// Bottom and top of each point in a stack (or from zero).
pub(super) fn spans(
    group: &Group,
    values: &[Vec<Option<f64>>],
    count: usize,
) -> Vec<Vec<Option<(f64, f64)>>> {
    let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
    let mut up = vec![0.0; count];
    let mut down = vec![0.0; count];
    values
        .iter()
        .map(|series| {
            (0..count)
                .map(|i| {
                    let v = series[i]?;
                    if !stacked {
                        return Some((0.0, v));
                    }
                    let base = if v >= 0.0 { &mut up[i] } else { &mut down[i] };
                    let from = *base;
                    *base += v;
                    Some((from, *base))
                })
                .collect()
        })
        .collect()
}
