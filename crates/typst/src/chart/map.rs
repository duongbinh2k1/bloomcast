//! Data → points: where a value and a category (or a scatter chart's x
//! value) fall in the plot's inner rectangle.

use super::canvas::Rect;
use super::scale::Scale;

/// The plot's inner rectangle and the scales that place data in it.
pub(super) struct Map {
    pub(super) area: Rect,
    pub(super) scale: Scale,
    pub(super) horizontal: bool,
    pub(super) reversed_values: bool,
    pub(super) reversed_categories: bool,
    pub(super) count: usize,
    pub(super) between: bool,
    /// Scatter charts: the x axis's scale, standing for the categories.
    pub(super) x: Option<Scale>,
    /// 3-D charts: the depth vector, from the front plane (where the
    /// series' front faces and the labels are) to the back wall.
    pub(super) depth: Option<(f64, f64)>,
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

    /// Where `x` falls along a scatter chart's x axis; `None` elsewhere.
    pub(super) fn x(&self, x: f64) -> Option<f64> {
        let mut t = self.x?.at(x).clamp(-0.05, 1.05);
        if self.reversed_categories {
            t = 1.0 - t;
        }
        Some(self.area.x + t * self.area.w)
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
