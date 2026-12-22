//! Attribute values of chart elements.

use crate::xml::Element;

/// The largest magnitude a chart value may have: Excel's own limit is
/// about 1e308, but a scale spanning such values overflows, so charts
/// beyond this are refused (and settings beyond it left automatic).
pub(super) const MAX_MAGNITUDE: f64 = 1e300;

/// The number in the `val` of child `name`, when within `MAX_MAGNITUDE`.
pub(super) fn number(element: &Element, name: &str) -> Option<f64> {
    element
        .child_val(name)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.abs() <= MAX_MAGNITUDE)
}

/// An XML boolean.
pub(super) fn truthy(value: &str) -> bool {
    matches!(value, "1" | "true" | "on")
}
