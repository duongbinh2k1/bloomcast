//! Charts on axes: columns, bars, lines, areas and scatter points, flat or
//! 3-D, with an optional secondary value axis. The plot's inner rectangle
//! is what is left once the axis titles and labels have their room
//! (here); the gridlines, labels and axis lines go around it (`grid.rs`),
//! the series inside (`series.rs`).

mod grid;

use super::canvas::{Canvas, Font, Measure, Rect};
use super::map::Map;
use super::read::{Axis, Chart, Crossing, Group, Kind, TextStyle};
use super::scale::Scale;
use super::series::{Context, Layers, areas, bars, lines, scatter};
use super::solid;
use super::ticks::{AUTOMATIC_AXIS, Categories, Ticks};

/// Column, bar, line, area and scatter charts.
pub(super) fn axes_chart(
    canvas: &mut Canvas,
    measure: &Measure<'_, '_>,
    chart: &Chart,
    plot: Rect,
    inner: bool,
    base: &TextStyle,
) {
    let frame = Frame::new(measure, chart, base);
    let mut area = if inner {
        plot
    } else {
        frame.reserve(canvas, measure, plot, base)
    };
    let depth = chart.depth.map(|view| {
        // The series' depth: about as deep as a column is wide, at most a
        // quarter of the plot; the front face gives the back its room.
        let along = if frame.horizontal { area.h } else { area.w };
        let slot = along / frame.categories.count as f64;
        let length = (slot * 0.6 * view.depth).min(area.w.min(area.h) * 0.25);
        let (dx, dy) = solid::vector(&view, length);
        area.w = (area.w - dx.abs()).max(1.0);
        area.h = (area.h - dy.abs()).max(1.0);
        area.x += (-dx).max(0.0);
        area.y += (-dy).max(0.0);
        (dx, dy)
    });
    frame.background(canvas, chart, area, measure.host);
    let map = |ticks: &Ticks<'_>| Map {
        area,
        scale: ticks.scale,
        horizontal: frame.horizontal,
        reversed_values: ticks.axis.reversed,
        // Bars sideways list the first category at the bottom.
        reversed_categories: frame.category_axis.reversed != frame.horizontal,
        count: frame.categories.count,
        between: frame.between,
        x: frame.x.as_ref().map(|x| x.scale),
        depth,
    };
    let primary = map(&frame.values);
    let secondary = frame.secondary.as_ref().map(map);
    frame.grid(canvas, measure, &primary, plot);
    if let (Some(ticks), Some(m)) = (&frame.secondary, &secondary) {
        frame.value_labels(canvas, measure, ticks, m, plot, Side::Right);
    }
    frame.category_labels(canvas, measure, &primary, plot);

    // Series, areas at the back and lines in front.
    let mut order: Vec<&Group> = chart.groups.iter().collect();
    order.sort_by_key(|g| match g.kind {
        Kind::Area => 0,
        Kind::Bar { .. } => 1,
        _ => 2,
    });
    let context = Context {
        measure,
        chart,
        base,
    };
    let mut layers = Layers::default();
    for group in order {
        let map = match &secondary {
            Some(m) if group.secondary => m,
            _ => &primary,
        };
        match group.kind {
            Kind::Bar { gap, overlap, .. } => bars(&mut layers, &context, group, map, gap, overlap),
            Kind::Line => lines(&mut layers, &context, group, map),
            Kind::Area => areas(&mut layers, &context, group, map),
            Kind::Scatter => scatter(&mut layers, &context, group, map),
            Kind::Pie { .. } | Kind::Radar { .. } => {}
        }
    }
    canvas.out.push_str(&layers.shapes.out);
    frame.axis_lines(canvas, measure.host, &primary);
    canvas.out.push_str(&layers.labels.out);
}

/// Which side of the plot a value axis's labels go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// The value an axis crossing falls at on `scale`.
fn crossing(crossing: Crossing, scale: &Scale) -> f64 {
    match crossing {
        Crossing::AutoZero => 0.0_f64.clamp(scale.min, scale.max),
        Crossing::Min => scale.min,
        Crossing::Max => scale.max,
        Crossing::At(at) => at.clamp(scale.min, scale.max),
    }
}

/// What the axes show, decided before the layout.
struct Frame<'c> {
    horizontal: bool,
    categories: Categories,
    category_axis: &'c Axis,
    category_font: Font,
    values: Ticks<'c>,
    secondary: Option<Ticks<'c>>,
    /// Scatter charts: the x axis.
    x: Option<Ticks<'c>>,
    between: bool,
    gap: f64,
    line: f64,
}

impl<'c> Frame<'c> {
    fn new(measure: &Measure<'_, '_>, chart: &'c Chart, base: &TextStyle) -> Self {
        let automatic: &'static Axis = &AUTOMATIC_AXIS;
        let horizontal = chart.groups.iter().any(|g| {
            matches!(
                g.kind,
                Kind::Bar {
                    horizontal: true,
                    ..
                }
            )
        });
        let categories = Categories::of(chart.groups.iter());
        let count = categories.count;
        let category_axis = chart.category_axis.as_ref().unwrap_or(automatic);
        let value_axis = chart.value_axis.as_ref().unwrap_or(automatic);
        let (primary, secondary): (Vec<&Group>, Vec<&Group>) =
            chart.groups.iter().partition(|g| !g.secondary);
        let values = Ticks::values(measure, chart, value_axis, &primary, count, base);
        let scatter = chart.groups.iter().any(|g| g.kind == Kind::Scatter);
        Frame {
            horizontal,
            categories,
            category_axis,
            category_font: measure.font(&base.with(&category_axis.text)),
            secondary: chart
                .secondary_axis
                .as_ref()
                .filter(|_| !secondary.is_empty())
                .map(|axis| Ticks::values(measure, chart, axis, &secondary, count, base)),
            x: scatter.then(|| Ticks::x(measure, chart, category_axis, base)),
            between: value_axis
                .between
                .unwrap_or_else(|| !chart.groups.iter().all(|g| g.kind == Kind::Area)),
            gap: values.font.size * 0.5,
            line: measure.line(&values.font),
            values,
        }
    }

    /// Draws the axis titles and returns the plot less them and the labels.
    fn reserve(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        plot: Rect,
        base: &TextStyle,
    ) -> Rect {
        let gap = self.gap;
        let mut area = self.titles(canvas, measure, plot, base);
        let value_width = self.values.widest(measure);
        if let Some(s) = &self.secondary {
            area.w -= s.widest(measure) + gap;
        }
        if self.horizontal {
            let category_width = if self.category_axis.labelled() {
                self.categories
                    .names
                    .iter()
                    .map(|c| measure.width(c, &self.category_font))
                    .fold(0.0, f64::max)
                    .min(area.w * 0.4)
            } else {
                0.0
            };
            area.x += category_width + gap;
            area.w -= category_width + gap;
            if self.values.shown {
                area.h -= self.line + gap;
                // Room for the last tick label's overhang.
                area.w -= value_width / 2.0;
            }
        } else {
            if self.values.shown {
                area.x += value_width + gap;
                area.w -= value_width + gap;
            }
            if let Some(x) = &self.x {
                if x.shown {
                    area.h -= measure.line(&x.font) + gap;
                    area.w -= x.widest(measure) / 2.0;
                }
            } else if self.category_axis.labelled() {
                self.room_for_categories(measure, plot, &mut area);
            }
            // Room for the top tick label's half height.
            area.y += self.line / 2.0;
            area.h -= self.line / 2.0;
        }
        area.w = area.w.max(1.0);
        area.h = area.h.max(1.0);
        area
    }

    /// Draws the axis titles: the value axis's beside it (turned when
    /// vertical), the category axis's below or beside, the secondary
    /// axis's on the right. Returns the plot less them.
    fn titles(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        plot: Rect,
        base: &TextStyle,
    ) -> Rect {
        let gap = self.gap;
        let mut area = plot;
        let title = |axis: &'c Axis| {
            axis.title.as_ref().map(|t| {
                let font = measure.font(&base.with(&t.style).with(&TextStyle {
                    bold: t.style.bold.or(Some(true)),
                    ..TextStyle::default()
                }));
                (t.text.as_str(), font)
            })
        };
        let value_title = title(self.values.axis);
        let category_title = title(self.category_axis);
        let (left, bottom) = if self.horizontal {
            (category_title, value_title)
        } else {
            (value_title, category_title)
        };
        let right = self.secondary.as_ref().and_then(|s| title(s.axis));
        for (side, title) in [(Side::Left, left), (Side::Right, right)] {
            let Some((text, font)) = title else {
                continue;
            };
            let h = measure.line(&font);
            let (x, turn) = match side {
                Side::Left => (area.x, -90.0),
                Side::Right => (area.x + area.w - h, 90.0),
            };
            let r = Rect {
                x: x + h / 2.0 - area.h / 2.0,
                y: area.y + area.h / 2.0 - h / 2.0,
                w: area.h,
                h,
            };
            canvas.text(r, "center + horizon", text, &font, turn);
            if side == Side::Left {
                area.x += h + gap;
            }
            area.w -= h + gap;
        }
        if let Some((text, font)) = bottom {
            let h = measure.line(&font);
            let r = Rect {
                y: area.y + area.h - h,
                h,
                ..area
            };
            canvas.text(r, "center + horizon", text, &font, 0.0);
            area.h -= h + gap;
        }
        area
    }

    /// Room below the plot for category labels, wrapped to their slot.
    fn room_for_categories(&self, measure: &Measure<'_, '_>, plot: Rect, area: &mut Rect) {
        let font = &self.category_font;
        let Categories { count, names } = &self.categories;
        let slot = area.w / *count as f64;
        let lines = names
            .iter()
            .map(|c| (measure.width(c, font) / (slot * 0.95).max(1.0)).ceil())
            .fold(1.0, f64::max)
            .min(3.0);
        area.h -= lines * measure.line(font) + self.gap;
        // Points on the edges: room for half the end labels.
        if !self.between && *count > 1 {
            let half = |c: Option<&String>| {
                c.map_or(0.0, |c| measure.width(c, font) / 2.0)
                    .min(area.w / 4.0)
            };
            let left = (half(names.first()) - (area.x - plot.x)).max(0.0);
            let right = half(names.get(count - 1));
            area.x += left;
            area.w -= left + right;
        }
    }
}
