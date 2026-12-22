//! An axis (`c:catAx`, `c:dateAx`, `c:valAx`): its scale, where it
//! crosses the other axis, its labels, lines and title.

use super::style::{look, text_style};
use super::text::title;
use super::value::{number, truthy};
use super::{Axis, Crossing, Reading, TickLabels};
use crate::xml::Element;

pub(super) fn axis(element: &Element, host: &Reading<'_>) -> Axis {
    let scaling = element.child("scaling");
    let format = element
        .child("numFmt")
        .filter(|f| !f.attr("sourceLinked").is_some_and(truthy))
        .and_then(|f| f.attr("formatCode"))
        .map(str::to_string);
    Axis {
        deleted: element.child_val("delete").is_some_and(truthy),
        position: element.child_val("axPos").unwrap_or("b").to_string(),
        gridlines: element
            .child("majorGridlines")
            .map(|g| look(g.child("spPr"), host)),
        format,
        min: scaling.and_then(|s| number(s, "min")),
        max: scaling.and_then(|s| number(s, "max")),
        major: number(element, "majorUnit").filter(|u| *u > 0.0),
        reversed: scaling.and_then(|s| s.child_val("orientation")) == Some("maxMin"),
        tick_labels: match element.child_val("tickLblPos") {
            Some("none") => TickLabels::None,
            Some("low") => TickLabels::Low,
            Some("high") => TickLabels::High,
            _ => TickLabels::NextTo,
        },
        crossing: match (element.child_val("crosses"), number(element, "crossesAt")) {
            (_, Some(at)) => Crossing::At(at),
            (Some("min"), _) => Crossing::Min,
            (Some("max"), _) => Crossing::Max,
            _ => Crossing::AutoZero,
        },
        between: element.child_val("crossBetween").map(|v| v == "between"),
        line: look(element.child("spPr"), host),
        text: text_style(element.child("txPr"), host),
        title: element
            .child("title")
            .map(|t| title(t, host))
            .filter(|t| !t.text.is_empty()),
    }
}
