//! `c:chartSpace` → [`Chart`]: the plot groups, their series with values
//! from the part's caches (or from the host, for a workbook's cells), the
//! axes, the title and the legend, with the fills, lines and text styles
//! they set. Anything this backend cannot draw is reported by name.

mod axis;
mod data;
mod model;
mod plot;
mod series;
mod style;
mod text;
mod value;

pub use model::{
    Axis, Chart, Crossing, Depth, Group, Grouping, Kind, Labels, Layout, Legend, Marker,
    MarkerShape, Series, TickLabels, Title,
};
pub use style::{Fill, Look, Stroke, TextStyle, look};

use super::Reading;
use crate::xml::Element;
use axis::axis;
use plot::plot;
use style::text_style;
use text::title;
use value::{number, truthy};

/// Reads a chart; `Err` names a feature this backend cannot draw.
pub fn chart(space: &Element, host: &Reading<'_>) -> Result<Chart, &'static str> {
    let chart = space.child("chart").ok_or("charts")?;
    let plot_area = chart.child("plotArea").ok_or("charts")?;
    let text = text_style(space.child("txPr"), host);
    let found = plot(chart, plot_area, host)?;
    let groups = found.groups;
    let pies = groups.iter().all(|g| matches!(g.kind, Kind::Pie { .. }));
    let category_axis = found.category.map(|a| axis(a, host));
    let value_axis = found.value.map(|a| axis(a, host));
    let secondary_axis = found.secondary.map(|a| axis(a, host));
    let auto_deleted = chart.child_val("autoTitleDeleted").is_some_and(truthy);
    let title = match chart.child("title") {
        // A title with no text of its own shows the only series' name.
        Some(t) => {
            let mut found = title(t, host);
            if found.text.is_empty() {
                found.text = automatic_title(&groups);
            }
            Some(found).filter(|t| !t.text.is_empty())
        }
        // An untitled pie of one series is titled by it, unless deleted.
        None if pies && !auto_deleted => Some(Title {
            text: automatic_title(&groups),
            style: TextStyle::default(),
        })
        .filter(|t| !t.text.is_empty()),
        None => None,
    };
    let legend = chart.child("legend").map(|l| Legend {
        position: l.child_val("legendPos").unwrap_or("r").to_string(),
        text: text_style(l.child("txPr"), host),
        hidden: l
            .elements()
            .filter(|e| e.name == "legendEntry")
            .filter(|e| e.child_val("delete").is_some_and(truthy))
            .filter_map(|e| e.child_val("idx")?.parse().ok())
            .collect(),
    });
    Ok(Chart {
        title,
        groups,
        category_axis,
        value_axis,
        secondary_axis,
        depth: found.depth,
        legend,
        area: look(space.child("spPr"), host),
        plot: look(plot_area.child("spPr"), host),
        plot_layout: plot_area.child("layout").and_then(manual_layout),
        text,
        date1904: space.child_val("date1904").is_some_and(truthy),
        rounded: space.child_val("roundedCorners").is_some_and(truthy),
    })
}

/// The automatic title: the only series' name, else nothing.
fn automatic_title(groups: &[Group]) -> String {
    let series: Vec<&Series> = groups.iter().flat_map(|g| &g.series).collect();
    match series.as_slice() {
        [one] => one.name.clone(),
        _ => String::new(),
    }
}

fn manual_layout(layout: &Element) -> Option<Layout> {
    let manual = layout.child("manualLayout")?;
    let value = |name: &str| number(manual, name);
    let edge = |name: &str| manual.child_val(name).is_none_or(|m| m == "edge");
    if !(edge("xMode") && edge("yMode")) {
        return None;
    }
    let (x, y, w, h) = (value("x")?, value("y")?, value("w")?, value("h")?);
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(Layout {
        x,
        y,
        w: w.min(1.0 - x),
        h: h.min(1.0 - y),
        inner: manual.child_val("layoutTarget") == Some("inner"),
    })
}
