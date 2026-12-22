//! Around the plot's inner rectangle: its fill, the gridlines (on the back
//! and side walls in 3-D), the tick and category labels, and the axis
//! lines where each axis crosses the other.

use super::{Frame, Side, crossing};
use crate::chart::canvas::{Canvas, Measure, Pen, Rect};
use crate::chart::draw::resolved_stroke;
use crate::chart::map::Map;
use crate::chart::read::{Chart, Fill, TickLabels};
use crate::chart::ticks::Ticks;
use crate::chart::{Host, grey};
use crate::drawingml::Paint;

impl Frame<'_> {
    /// The plot area's fill and border.
    pub(super) fn background(
        &self,
        canvas: &mut Canvas,
        chart: &Chart,
        area: Rect,
        host: &Host<'_>,
    ) {
        let fill = match chart.plot.fill {
            Some(Fill::Solid(p)) => Some(p),
            _ => None,
        };
        let stroke = chart
            .plot
            .stroke
            .and_then(|s| resolved_stroke(Some(s), Paint::solid(grey(host, 0.75)), 0.75));
        canvas.rect(area, fill, stroke);
    }

    /// Where the category (or x) axis line runs: across the value axis
    /// at its crossing.
    fn category_line(&self, map: &Map) -> f64 {
        map.value(crossing(self.category_axis.crossing, &map.scale))
    }

    /// Where a scatter chart's y axis runs along the x axis; `None` on
    /// other charts, whose value axis keeps to the plot's left edge.
    fn value_line(&self, map: &Map) -> Option<f64> {
        let x = self.x.as_ref()?;
        map.x(crossing(self.values.axis.crossing, &x.scale))
    }

    /// Gridlines of both axes and the primary value axis's labels.
    pub(super) fn grid(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        map: &Map,
        plot: Rect,
    ) {
        let host = measure.host;
        let colour = Paint::solid(grey(host, 0.85));
        let area = map.area;
        let (dx, dy) = map.depth.unwrap_or((0.0, 0.0));
        // In 3-D the gridlines run along the back wall and the side wall
        // (or the floor, for bars sideways).
        let rule = |canvas: &mut Canvas, from: (f64, f64), to: (f64, f64), stroke: Pen| {
            if map.depth.is_some() {
                canvas.line(from, (from.0 + dx, from.1 + dy), stroke);
            }
            canvas.line((from.0 + dx, from.1 + dy), (to.0 + dx, to.1 + dy), stroke);
        };
        if let Some(look) = &self.values.axis.gridlines
            && let Some(stroke) = resolved_stroke(look.stroke, colour, 0.75)
        {
            for tick in &self.values.ticks {
                let at = map.value(*tick);
                if self.horizontal {
                    rule(canvas, (at, area.y + area.h), (at, area.y), stroke);
                } else {
                    rule(canvas, (area.x, at), (area.x + area.w, at), stroke);
                }
            }
        }
        if let Some(x) = &self.x
            && let Some(look) = &x.axis.gridlines
            && let Some(stroke) = resolved_stroke(look.stroke, colour, 0.75)
        {
            for at in x.ticks.iter().filter_map(|t| map.x(*t)) {
                rule(canvas, (at, area.y + area.h), (at, area.y), stroke);
            }
        }
        self.value_labels(canvas, measure, &self.values, map, plot, Side::Left);
    }

    /// A value axis's tick labels: on `side` of the plot (beside a scatter
    /// chart's y axis where it crosses), or below it for bars sideways.
    pub(super) fn value_labels(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        ticks: &Ticks<'_>,
        map: &Map,
        plot: Rect,
        side: Side,
    ) {
        if !ticks.shown {
            return;
        }
        let area = map.area;
        let (gap, line) = (self.gap, self.line);
        let side = match ticks.axis.tick_labels {
            TickLabels::High => Side::Right,
            _ => side,
        };
        let left_edge = match ticks.axis.tick_labels {
            TickLabels::NextTo => self.value_line(map).unwrap_or(area.x),
            _ => area.x,
        };
        for (tick, label) in ticks.ticks.iter().zip(&ticks.labels) {
            let at = map.value(*tick);
            if self.horizontal {
                let w = measure.width(label, &ticks.font) + 4.0;
                let r = Rect {
                    x: at - w / 2.0,
                    y: area.y + area.h + gap * 0.6,
                    w,
                    h: line,
                };
                canvas.text(r, "center + top", label, &ticks.font, 0.0);
                continue;
            }
            let (r, align) = match side {
                Side::Right => {
                    let x = area.x + area.w + gap * 0.6;
                    let w = (plot.x + plot.w - x).max(1.0);
                    (
                        Rect {
                            x,
                            w,
                            ..Rect::default()
                        },
                        "left + horizon",
                    )
                }
                Side::Left => {
                    let w = measure
                        .width(label, &ticks.font)
                        .max(left_edge - plot.x - gap * 0.6);
                    let x = left_edge - gap * 0.6 - w;
                    (
                        Rect {
                            x,
                            w,
                            ..Rect::default()
                        },
                        "right + horizon",
                    )
                }
            };
            let r = Rect {
                y: at - line / 2.0,
                h: line,
                ..r
            };
            canvas.text(r, align, label, &ticks.font, 0.0);
        }
    }

    /// Category labels, or a scatter chart's x values beside its x axis.
    pub(super) fn category_labels(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        map: &Map,
        plot: Rect,
    ) {
        let area = map.area;
        let below = area.y + area.h + self.gap * 0.6;
        if let Some(x) = &self.x {
            if x.shown {
                self.x_labels(canvas, measure, x, map, below);
            }
            return;
        }
        if !self.category_axis.labelled() {
            return;
        }
        let font = &self.category_font;
        let slot = map.slot();
        let rotation = self.category_axis.text.rotation.unwrap_or(0.0);
        let names = &self.categories.names;
        for (i, c) in names.iter().enumerate().take(self.categories.count) {
            let centre = map.category(i, true);
            if self.horizontal {
                let h = measure
                    .height(c, font, area.x - plot.x - self.gap)
                    .min(slot);
                let r = Rect {
                    x: plot.x,
                    y: centre - h / 2.0,
                    w: (area.x - plot.x - self.gap * 0.6).max(1.0),
                    h,
                };
                canvas.text(r, "right + horizon", c, font, 0.0);
            } else {
                let w = slot * 0.95;
                let r = Rect {
                    x: centre - w / 2.0,
                    y: below,
                    w,
                    h: plot.y + plot.h - below,
                };
                canvas.text(r, "center + top", c, font, rotation);
            }
        }
    }

    /// A scatter chart's x tick labels: below its x axis where it crosses
    /// (`nextTo`), or at the plot's bottom or top edge.
    fn x_labels(
        &self,
        canvas: &mut Canvas,
        measure: &Measure<'_, '_>,
        x: &Ticks<'_>,
        map: &Map,
        below: f64,
    ) {
        let line = measure.line(&x.font);
        let y = match x.axis.tick_labels {
            TickLabels::NextTo => self.category_line(map) + self.gap * 0.6,
            TickLabels::High => map.area.y - self.gap * 0.6 - line,
            _ => below,
        };
        for (tick, label) in x.ticks.iter().zip(&x.labels) {
            let Some(at) = map.x(*tick) else {
                continue;
            };
            let w = measure.width(label, &x.font) + 4.0;
            let r = Rect {
                x: at - w / 2.0,
                y,
                w,
                h: line,
            };
            canvas.text(r, "center + top", label, &x.font, 0.0);
        }
    }

    /// The category axis line where it crosses the value axis, and the
    /// value axis line when the chart draws one.
    pub(super) fn axis_lines(&self, canvas: &mut Canvas, host: &Host<'_>, map: &Map) {
        let area = map.area;
        let auto = Paint::solid(grey(host, 0.75));
        if !self.category_axis.deleted
            && let Some(stroke) = resolved_stroke(self.category_axis.line.stroke, auto, 0.75)
        {
            let at = self.category_line(map);
            if self.horizontal {
                canvas.line((at, area.y), (at, area.y + area.h), stroke);
            } else {
                canvas.line((area.x, at), (area.x + area.w, at), stroke);
            }
        }
        let value_axis = self.values.axis;
        if !value_axis.deleted
            && let Some(stroke) = value_axis
                .line
                .stroke
                .and_then(|s| resolved_stroke(Some(s), auto, 0.75))
        {
            if self.horizontal {
                let bottom = area.y + area.h;
                canvas.line((area.x, bottom), (area.x + area.w, bottom), stroke);
            } else {
                let at = self.value_line(map).unwrap_or(area.x);
                canvas.line((at, area.y), (at, area.y + area.h), stroke);
            }
        }
    }
}
