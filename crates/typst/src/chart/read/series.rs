//! A plot group (`c:barChart`, `c:scatterChart`, `c:pie3DChart`…) and
//! its series.

use super::data::{numbers, strings};
use super::style::look;
use super::text::labels;
use super::value::{MAX_MAGNITUDE, number, truthy};
use super::{Depth, Group, Grouping, Kind, Marker, MarkerShape, Reading, Series};
use crate::xml::Element;

/// The group `element`; `depth` is the view of a 3-D one.
pub(super) fn group(
    element: &Element,
    depth: Option<Depth>,
    host: &Reading<'_>,
) -> Result<Group, &'static str> {
    let first_angle = number(element, "firstSliceAng").unwrap_or(0.0);
    let kind = match element.name.as_str() {
        "barChart" | "bar3DChart" => Kind::Bar {
            horizontal: element.child_val("barDir") == Some("bar"),
            gap: number(element, "gapWidth").unwrap_or(150.0),
            overlap: number(element, "overlap").unwrap_or(0.0),
        },
        "lineChart" => Kind::Line,
        "areaChart" => Kind::Area,
        "scatterChart" => Kind::Scatter,
        "radarChart" => Kind::Radar {
            filled: element.child_val("radarStyle") == Some("filled"),
        },
        "pieChart" => Kind::Pie {
            hole: 0.0,
            first_angle,
        },
        // A 3-D pie turns by the view's rotation instead.
        "pie3DChart" => Kind::Pie {
            hole: 0.0,
            first_angle: depth.map_or(0.0, |d| d.turn),
        },
        "doughnutChart" => Kind::Pie {
            hole: number(element, "holeSize")
                .unwrap_or(50.0)
                .clamp(10.0, 90.0)
                / 100.0,
            first_angle,
        },
        // Bubble, stock, surface, bar of pie, 3-D lines and areas…
        _ => return Err("charts"),
    };
    let grouping = match element.child_val("grouping") {
        Some("stacked") => Grouping::Stacked,
        Some("percentStacked") => Grouping::Percent,
        Some("clustered") => Grouping::Clustered,
        Some("standard") => Grouping::Standard,
        _ if matches!(kind, Kind::Bar { .. }) => Grouping::Clustered,
        _ => Grouping::Standard,
    };
    if element.name == "bar3DChart" {
        // Series one behind another, and cylinders, cones or pyramids.
        let boxes = |e: &Element| e.child_val("shape").is_none_or(|s| s == "box");
        if grouping == Grouping::Standard
            || !boxes(element)
            || !element.elements().filter(|e| e.name == "ser").all(boxes)
        {
            return Err("charts");
        }
    }
    let scatter_style = element.child_val("scatterStyle");
    let markers = match kind {
        Kind::Scatter => !matches!(scatter_style, Some("line" | "smooth")),
        Kind::Radar { .. } => element.child_val("radarStyle") == Some("marker"),
        _ => element.child_val("marker").is_none_or(truthy),
    };
    let series = element
        .elements()
        .filter(|e| e.name == "ser")
        .map(|s| series(s, host))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Group {
        kind,
        grouping,
        vary: element.child_val("varyColors").is_some_and(truthy),
        series,
        labels: element.child("dLbls").map(|l| labels(l, host)),
        markers,
        joined: scatter_style != Some("marker"),
        secondary: false,
    })
}

fn series(element: &Element, host: &Reading<'_>) -> Result<Series, &'static str> {
    if element.child("trendline").is_some() || element.child("errBars").is_some() {
        return Err("charts");
    }
    let index = element
        .child_val("idx")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let name = element
        .child("tx")
        .map(|tx| match tx.child("v") {
            Some(v) => v.text(),
            None => strings(tx, host).into_iter().next().unwrap_or_default(),
        })
        .unwrap_or_else(|| format!("Series{}", index + 1));
    // A scatter series' x values stand where the categories do.
    let x_values = element.child("xVal");
    let categories = element
        .child("cat")
        .or(x_values)
        .map(|c| strings(c, host))
        .unwrap_or_default();
    let x = x_values
        .filter(|x| {
            x.elements()
                .any(|e| matches!(e.name.as_str(), "numRef" | "numLit"))
        })
        .map(|x| numbers(x, host).0);
    let (values, format) = match element.child("val").or_else(|| element.child("yVal")) {
        Some(v) => numbers(v, host),
        None => (Vec::new(), "General".to_string()),
    };
    let huge = |v: &f64| v.abs() > MAX_MAGNITUDE;
    if values.iter().flatten().any(huge) || x.iter().flatten().flatten().any(huge) {
        return Err("charts");
    }
    let marker = element.child("marker").map(|m| Marker {
        shape: match m.child_val("symbol") {
            Some("none") => MarkerShape::None,
            Some("square") => MarkerShape::Square,
            Some("diamond") => MarkerShape::Diamond,
            Some("triangle") => MarkerShape::Triangle,
            _ => MarkerShape::Circle,
        },
        size: number(m, "size").unwrap_or(5.0).clamp(2.0, 72.0),
        look: look(m.child("spPr"), host),
    });
    let point_elements = || {
        element
            .elements()
            .filter(|e| e.name == "dPt")
            .filter_map(|p| Some((p.child_val("idx")?.parse::<usize>().ok()?, p)))
    };
    let points = point_elements()
        .map(|(i, p)| (i, look(p.child("spPr"), host)))
        .collect();
    let explosions = point_elements()
        .filter_map(|(i, p)| Some((i, explosion(p)?)))
        .collect();
    Ok(Series {
        name,
        index,
        categories,
        x,
        values,
        format,
        look: look(element.child("spPr"), host),
        points,
        explosion: explosion(element).unwrap_or(0.0),
        explosions,
        marker,
        labels: element.child("dLbls").map(|l| labels(l, host)),
        smooth: element.child_val("smooth").is_some_and(truthy),
    })
}

/// `c:explosion`: how far a slice is pulled out, as a share of the radius.
fn explosion(element: &Element) -> Option<f64> {
    number(element, "explosion").map(|e| e.clamp(0.0, 400.0) / 100.0)
}
