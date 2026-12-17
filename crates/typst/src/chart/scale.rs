//! The value axis's range and major unit, chosen the way Excel does when
//! the chart leaves them automatic: zero kept in view when the data stays
//! on one side of it, a little headroom above the largest value, and a
//! step of 1, 2 or 5 times a power of ten.

/// An axis from `min` to `max` with ticks every `step`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Scale {
    /// The tick values, `min` and `max` included.
    pub fn ticks(&self) -> Vec<f64> {
        let count = ((self.max - self.min) / self.step).round();
        if !count.is_finite() || count <= 0.0 {
            return vec![self.min, self.max];
        }
        let count = (count as usize).min(MAX_TICKS);
        (0..=count)
            .map(|i| clean(self.min + self.step * i as f64))
            .collect()
    }

    /// Where `value` falls, 0 at `min` and 1 at `max`.
    pub fn at(&self, value: f64) -> f64 {
        if self.max <= self.min {
            return 0.0;
        }
        (value - self.min) / (self.max - self.min)
    }
}

/// About how many steps an automatic axis has (Excel and LibreOffice
/// show 5 to 10 on a chart of ordinary size).
const TARGET_STEPS: f64 = 8.0;

/// More ticks than this means the major unit was a mistake.
const MAX_TICKS: usize = 200;

/// Settings of the axis (`None`: automatic) and the data's extremes.
pub fn scale(
    low: f64,
    high: f64,
    fixed_min: Option<f64>,
    fixed_max: Option<f64>,
    major: Option<f64>,
) -> Scale {
    let (mut low, mut high) = if low <= high { (low, high) } else { (0.0, 1.0) };
    if !low.is_finite() || !high.is_finite() {
        (low, high) = (0.0, 1.0);
    }
    // Zero stays in view unless the data sits far from it.
    if low >= 0.0 && low <= high * 5.0 / 6.0 {
        low = 0.0;
    }
    if high <= 0.0 && high >= low * 5.0 / 6.0 {
        high = 0.0;
    }
    if low == high {
        let span = if low == 0.0 { 1.0 } else { low.abs() };
        if low >= 0.0 {
            (low, high) = (0.0_f64.min(low), high + span);
        } else {
            (low, high) = (low - span, 0.0_f64.max(high));
        }
    }
    let low = fixed_min.unwrap_or(low);
    let high = fixed_max.unwrap_or(high);
    let (low, high) = if high > low {
        (low, high)
    } else {
        (low, low + 1.0)
    };
    let step = major
        .filter(|m| (high - low) / m <= MAX_TICKS as f64)
        .unwrap_or_else(|| nice((high - low) / TARGET_STEPS));
    // Headroom: Excel adds about 5% of the range before rounding up.
    let min = match fixed_min {
        Some(m) => m,
        None if low < 0.0 => (step * ((low - (high - low) * 0.05) / step).floor()).min(0.0),
        None => step * (low / step).floor(),
    };
    let max = match fixed_max {
        Some(m) => m,
        None if high > 0.0 => step * ((high + (high - low) * 0.05) / step).ceil(),
        None => step * (high / step).ceil(),
    };
    let max = if max > min { max } else { min + step };
    Scale {
        min: clean(min),
        max: clean(max),
        step,
    }
}

/// The smallest of 1, 2 or 5 × 10ⁿ at least `raw`.
fn nice(raw: f64) -> f64 {
    if raw.is_nan() || raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    let fraction = raw / power;
    let nice = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * power
}

/// Rounds away floating-point dust (0.30000000000000004 → 0.3).
fn clean(value: f64) -> f64 {
    let rounded = (value * 1e9).round() / 1e9;
    if rounded == 0.0 { 0.0 } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_data_starts_at_zero_with_headroom() {
        let s = scale(4.3, 19.5, None, None, None);
        assert_eq!((s.min, s.max, s.step), (0.0, 25.0, 5.0));
        assert_eq!(s.ticks(), vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0]);
        let s = scale(0.0, 52.5, None, None, None);
        assert_eq!((s.min, s.max, s.step), (0.0, 60.0, 10.0));
    }

    #[test]
    fn negative_values_and_fractions() {
        let s = scale(-1.5, 4.8, None, None, None);
        assert_eq!(s.step, 1.0);
        assert_eq!((s.min, s.max), (-2.0, 6.0));
        let s = scale(0.0, 0.3, None, None, None);
        assert_eq!(s.step, 0.05);
        assert_eq!(s.ticks().last(), Some(&0.35));
    }

    #[test]
    fn data_far_from_zero_keeps_its_range() {
        let s = scale(950.0, 1000.0, None, None, None);
        assert!(s.min >= 900.0 && s.min <= 950.0, "{s:?}");
    }

    #[test]
    fn fixed_bounds_and_unit_win() {
        let s = scale(3.0, 7.0, Some(0.0), Some(1.0), Some(0.1));
        assert_eq!((s.min, s.max, s.step), (0.0, 1.0, 0.1));
        assert_eq!(s.ticks().len(), 11);
    }

    #[test]
    fn empty_and_flat_data() {
        let s = scale(0.0, 0.0, None, None, None);
        assert!(s.max > s.min);
        let s = scale(5.0, 5.0, None, None, None);
        assert_eq!(s.min, 0.0);
        assert!(s.max >= 5.0);
    }
}
