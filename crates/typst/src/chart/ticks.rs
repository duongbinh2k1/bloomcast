//! What an axis shows before any layout: the categories of a chart's
//! series, and a value axis's scale, tick values and their labels.

use std::sync::LazyLock;

use super::canvas::{Font, Measure};
use super::draw::format_number;
use super::read::{Axis, Chart, Crossing, Group, Grouping, Look, TextStyle, TickLabels};
use super::scale::{Scale, scale};
use super::stack::extent;

/// The categories along a chart's category axis.
pub(super) struct Categories {
    /// As many as the longest series has points (at least one).
    pub count: usize,
    /// Named by the first series that names them; 1, 2, 3… otherwise.
    pub names: Vec<String>,
}

impl Categories {
    pub fn of<'g>(groups: impl Iterator<Item = &'g Group> + Clone) -> Self {
        let series = groups.flat_map(|g| &g.series);
        let count = series
            .clone()
            .map(|s| s.values.len().max(s.categories.len()))
            .max()
            .unwrap_or(0)
            .max(1);
        let names = series
            .map(|s| &s.categories)
            .find(|c| !c.is_empty())
            .cloned()
            .unwrap_or_else(|| (1..=count).map(|i| i.to_string()).collect());
        Categories { count, names }
    }
}

/// An axis no chart part describes: everything automatic.
pub(super) static AUTOMATIC_AXIS: LazyLock<Axis> = LazyLock::new(|| Axis {
    deleted: false,
    position: String::new(),
    gridlines: None,
    format: None,
    min: None,
    max: None,
    major: None,
    reversed: false,
    tick_labels: TickLabels::NextTo,
    crossing: Crossing::AutoZero,
    between: None,
    line: Look::default(),
    text: TextStyle::default(),
    title: None,
});

/// A value axis (or a scatter chart's x axis): its scale and tick labels.
pub(super) struct Ticks<'c> {
    pub axis: &'c Axis,
    pub scale: Scale,
    pub ticks: Vec<f64>,
    pub labels: Vec<String>,
    pub font: Font,
    pub shown: bool,
}

impl<'c> Ticks<'c> {
    fn new(
        measure: &Measure<'_, '_>,
        chart: &Chart,
        axis: &'c Axis,
        scale: Scale,
        format: String,
        base: &TextStyle,
    ) -> Self {
        let ticks = scale.ticks();
        let labels = ticks
            .iter()
            .map(|t| format_number(*t, &format, chart.date1904))
            .collect();
        Ticks {
            axis,
            scale,
            ticks,
            labels,
            font: measure.font(&base.with(&axis.text)),
            shown: axis.labelled(),
        }
    }

    /// The value axis of `groups`, `count` categories long.
    pub fn values(
        measure: &Measure<'_, '_>,
        chart: &Chart,
        axis: &'c Axis,
        groups: &[&Group],
        count: usize,
        base: &TextStyle,
    ) -> Self {
        let percent = groups.iter().any(|g| g.grouping == Grouping::Percent);
        let (low, high) = extent(groups.iter().copied(), count);
        let scale = if percent {
            scale(
                0.0,
                1.0,
                axis.min.or(Some(if low < 0.0 { -1.0 } else { 0.0 })),
                axis.max.or(Some(1.0)),
                axis.major.or(Some(0.1)),
            )
        } else {
            scale(low, high, axis.min, axis.max, axis.major)
        };
        let format = axis.format.clone().unwrap_or_else(|| {
            if percent {
                "0%".to_string()
            } else {
                groups
                    .first()
                    .and_then(|g| g.series.first())
                    .map(|s| s.format.clone())
                    .unwrap_or_else(|| "General".to_string())
            }
        });
        Self::new(measure, chart, axis, scale, format, base)
    }

    /// A scatter chart's x axis: its series' x values (or 1, 2, 3…).
    pub fn x(measure: &Measure<'_, '_>, chart: &Chart, axis: &'c Axis, base: &TextStyle) -> Self {
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for series in chart.groups.iter().flat_map(|g| &g.series) {
            let xs: Vec<f64> = match &series.x {
                Some(xs) => xs.iter().flatten().copied().collect(),
                None => (1..=series.values.len()).map(|i| i as f64).collect(),
            };
            for x in xs {
                low = low.min(x);
                high = high.max(x);
            }
        }
        let scale = scale(low, high, axis.min, axis.max, axis.major);
        let format = axis.format.clone().unwrap_or_else(|| "General".to_string());
        Self::new(measure, chart, axis, scale, format, base)
    }

    pub fn widest(&self, measure: &Measure<'_, '_>) -> f64 {
        if !self.shown {
            return 0.0;
        }
        self.labels
            .iter()
            .map(|l| measure.width(l, &self.font))
            .fold(0.0, f64::max)
    }
}
