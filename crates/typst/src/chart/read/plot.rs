//! The plot area: its groups, the axes each is drawn on and a 3-D view.
//! A group names its category (or x) and value axes by id; the first
//! group's pair is the primary one, and groups on another pair are drawn
//! against a secondary value axis, their category axis hidden as Office
//! hides it. What this backend cannot draw is refused.

use std::collections::HashMap;

use super::series::group;
use super::value::{number, truthy};
use super::{Depth, Group, Kind, Reading};
use crate::xml::Element;

/// Spokes a radar may have: more is no chart a page can show.
const MAX_SPOKES: usize = 360;

/// The groups and the axis elements they use.
pub(super) struct Plot<'e> {
    pub groups: Vec<Group>,
    pub category: Option<&'e Element>,
    pub value: Option<&'e Element>,
    pub secondary: Option<&'e Element>,
    pub depth: Option<Depth>,
}

pub(super) fn plot<'e>(
    chart: &Element,
    area: &'e Element,
    host: &Reading<'_>,
) -> Result<Plot<'e>, &'static str> {
    let mut axes: HashMap<&str, &Element> = HashMap::new();
    let mut found: Vec<&Element> = Vec::new();
    for element in area.elements() {
        match element.name.as_str() {
            "catAx" | "valAx" | "dateAx" => {
                if let Some(id) = element.child_val("axId") {
                    axes.insert(id, element);
                }
            }
            "layout" | "spPr" | "extLst" => {}
            name if name.ends_with("Chart") => found.push(element),
            // A data table under the plot, a series axis (3-D series one
            // behind another).
            _ => return Err("charts"),
        }
    }
    // A 3-D chart is one group on its own.
    let solid = found.iter().any(|e| e.name.ends_with("3DChart"));
    if solid && found.len() != 1 {
        return Err("charts");
    }
    let depth = match found.first() {
        Some(group) if solid => Some(view(chart, group)?),
        _ => None,
    };
    let groups = found
        .iter()
        .map(|e| group(e, depth, host))
        .collect::<Result<Vec<_>, _>>()?;
    drawable(&groups)?;
    if matches!(groups[0].kind, Kind::Pie { .. }) {
        return Ok(Plot {
            groups,
            category: None,
            value: None,
            secondary: None,
            depth,
        });
    }
    on_axes(groups, &found, &axes, depth)
}

/// Combinations of groups the drawing handles: one pie (or doughnut) of
/// one series, a radar or a scatter chart alone, or bars, lines and areas
/// together, sideways bars only with sideways bars.
fn drawable(groups: &[Group]) -> Result<(), &'static str> {
    let first = groups.first().ok_or("charts")?;
    let alone = |g: &Group| {
        matches!(
            g.kind,
            Kind::Pie { .. } | Kind::Scatter | Kind::Radar { .. }
        )
    };
    if groups.len() > 1 && groups.iter().any(alone) {
        return Err("charts");
    }
    match first.kind {
        // Doughnuts of several series are rings in rings.
        Kind::Pie { .. } if first.series.len() > 1 => return Err("charts"),
        Kind::Radar { .. } => {
            let spokes = first
                .series
                .iter()
                .map(|s| s.values.len().max(s.categories.len()))
                .max()
                .unwrap_or(0);
            if !(3..=MAX_SPOKES).contains(&spokes) {
                return Err("charts");
            }
        }
        _ => {}
    }
    if groups.iter().any(sideways) && !groups.iter().all(sideways) {
        return Err("charts");
    }
    Ok(())
}

fn sideways(group: &Group) -> bool {
    matches!(
        group.kind,
        Kind::Bar {
            horizontal: true,
            ..
        }
    )
}

/// Pairs the groups with their axes: the first group's pair is primary,
/// one other pair secondary.
fn on_axes<'e>(
    mut groups: Vec<Group>,
    found: &[&Element],
    axes: &HashMap<&str, &'e Element>,
    depth: Option<Depth>,
) -> Result<Plot<'e>, &'static str> {
    let pairs = found
        .iter()
        .map(|e| {
            let ids: Vec<&str> = e
                .elements()
                .filter(|c| c.name == "axId")
                .filter_map(|c| c.attr("val"))
                .collect();
            match ids.as_slice() {
                [category, value, ..] => Ok((*category, *value)),
                _ => Err("charts"),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let primary = pairs[0];
    let other = pairs.iter().copied().find(|p| *p != primary);
    if pairs.iter().any(|p| *p != primary && Some(*p) != other) {
        return Err("charts");
    }
    for (group, pair) in groups.iter_mut().zip(&pairs) {
        group.secondary = *pair != primary;
    }
    let get = |id: &str| axes.get(id).copied().ok_or("charts");
    let (category, value) = (get(primary.0)?, get(primary.1)?);
    let scatter = matches!(groups[0].kind, Kind::Scatter);
    if value.name != "valAx" || (category.name == "valAx") != scatter {
        return Err("charts");
    }
    let secondary = match other {
        None => None,
        Some((c, v)) => {
            let hidden = c == primary.0 || get(c)?.child_val("delete").is_some_and(truthy);
            let value = get(v)?;
            if value.name != "valAx" || !hidden || groups.iter().any(sideways) {
                return Err("charts");
            }
            Some(value)
        }
    };
    // Logarithmic scales are drawn linear: refused.
    let logarithmic = |axis: &Element| {
        axis.child("scaling")
            .is_some_and(|s| s.child("logBase").is_some())
    };
    if [Some(category), Some(value), secondary]
        .into_iter()
        .flatten()
        .any(logarithmic)
    {
        return Err("charts");
    }
    Ok(Plot {
        groups,
        category: Some(category),
        value: Some(value),
        secondary,
        depth,
    })
}

/// `c:view3D` of a 3-D group, as far as the oblique projection shows it:
/// bars at right angles seen from the front-left or front-right (a
/// perspective view shrinks the far columns), pies seen from above.
fn view(chart: &Element, group: &Element) -> Result<Depth, &'static str> {
    let view = chart.child("view3D");
    let pie = group.name == "pie3DChart";
    let get = |name: &str, default: f64| view.and_then(|v| number(v, name)).unwrap_or(default);
    let right_angles = view.and_then(|v| v.child_val("rAngAx")).is_none_or(truthy);
    let depth = Depth {
        tilt: get("rotX", if pie { 30.0 } else { 15.0 }).clamp(-90.0, 90.0),
        turn: get("rotY", if pie { 0.0 } else { 20.0 }).rem_euclid(360.0),
        depth: get("depthPercent", 100.0).clamp(20.0, 2000.0) / 100.0,
    };
    let from_behind = depth.turn > 90.0 && depth.turn < 270.0;
    if pie && depth.tilt < 0.0 || !pie && (!right_angles || from_behind) {
        return Err("charts");
    }
    Ok(depth)
}
