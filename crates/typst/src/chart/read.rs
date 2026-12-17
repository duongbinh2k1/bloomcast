//! `c:chartSpace` → [`Chart`]: the plot groups, their series with values
//! from the part's caches (or from the host, for a workbook's cells), the
//! axes, the title and the legend, with the fills, lines and text styles
//! they set. Anything this backend cannot draw is reported by name.

use std::collections::HashMap;

use super::Reading as Host;
use crate::slides::colour::{self, Paint};
use crate::xml::Element;

/// Text properties, each `None` until a level sets it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextStyle {
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub colour: Option<Paint>,
    pub font: Option<String>,
    /// Rotation of the text in degrees (`bodyPr/@rot`), for axis labels.
    pub rotation: Option<f64>,
}

impl TextStyle {
    /// `self` with what `over` sets on top.
    pub fn with(&self, over: &TextStyle) -> TextStyle {
        TextStyle {
            size: over.size.or(self.size),
            bold: over.bold.or(self.bold),
            italic: over.italic.or(self.italic),
            colour: over.colour.or(self.colour),
            font: over.font.clone().or_else(|| self.font.clone()),
            rotation: over.rotation.or(self.rotation),
        }
    }
}

/// A fill: `None` in a field means "not set here".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    None,
    Solid(Paint),
}

/// An outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// `c:ln/a:noFill`: no line at all.
    pub hidden: bool,
    /// `None`: the automatic colour.
    pub paint: Option<Paint>,
    pub width: Option<f64>,
    pub dashed: bool,
}

/// Fill and outline of a shape (`c:spPr`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    Standard,
    Clustered,
    Stacked,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Columns (`horizontal: false`) or bars.
    Bar {
        horizontal: bool,
        gap: f64,
        overlap: f64,
    },
    Line,
    Area,
    /// A pie, or a doughnut with its hole (share of the radius).
    Pie {
        hole: f64,
        first_angle: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerShape {
    None,
    Circle,
    Square,
    Diamond,
    Triangle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub shape: MarkerShape,
    pub size: f64,
    pub look: Look,
}

/// Which parts of a data label show (`c:dLbls`/`c:dLbl`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Labels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    /// `c:dLblPos`: `outEnd`, `inEnd`, `ctr`, `inBase`, `t`, `b`, `l`, `r`, `bestFit`.
    pub position: Option<String>,
    pub format: Option<String>,
    pub text: TextStyle,
}

impl Labels {
    pub fn any(&self) -> bool {
        self.value || self.percent || self.category || self.series
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    /// `c:idx`: picks the automatic colour.
    pub index: usize,
    pub categories: Vec<String>,
    pub values: Vec<Option<f64>>,
    pub format: String,
    pub look: Look,
    /// Per-point looks (`c:dPt`), for pies mostly.
    pub points: HashMap<usize, Look>,
    pub marker: Option<Marker>,
    pub labels: Option<Labels>,
    pub smooth: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub kind: Kind,
    pub grouping: Grouping,
    /// One colour per point rather than per series.
    pub vary: bool,
    pub series: Vec<Series>,
    pub labels: Option<Labels>,
    /// Line charts: markers unless the group or a series turns them off.
    pub markers: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub deleted: bool,
    /// `b`, `l`, `t` or `r`.
    pub position: String,
    pub gridlines: Option<Look>,
    pub format: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub reversed: bool,
    pub labels: bool,
    /// `c:crossBetween` of a value axis: `true` puts points in the middle
    /// of their category, `false` (`midCat`) on its edges.
    pub between: Option<bool>,
    pub line: Look,
    pub text: TextStyle,
    pub title: Option<Title>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub text: String,
    pub style: TextStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Legend {
    /// `r`, `l`, `t`, `b` or `tr`.
    pub position: String,
    pub text: TextStyle,
    /// Entries removed with `c:legendEntry/c:delete`.
    pub hidden: Vec<usize>,
}

/// A fraction of the chart for the plot area (`c:manualLayout`, edge mode).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// `inner`: the rectangle the series are drawn in, without the axis labels.
    pub inner: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub title: Option<Title>,
    pub groups: Vec<Group>,
    pub category_axis: Option<Axis>,
    pub value_axis: Option<Axis>,
    pub legend: Option<Legend>,
    pub area: Look,
    pub plot: Look,
    pub plot_layout: Option<Layout>,
    pub text: TextStyle,
    pub date1904: bool,
    pub rounded: bool,
}

/// Reads a chart; `Err` names a feature this backend cannot draw.
pub fn chart(space: &Element, host: &Host<'_>) -> Result<Chart, &'static str> {
    let chart = space.child("chart").ok_or("charts")?;
    let plot = chart.child("plotArea").ok_or("charts")?;
    let text = text_style(space.child("txPr"), host);
    let mut groups = Vec::new();
    let mut axes: Vec<&Element> = Vec::new();
    for element in plot.elements() {
        match element.name.as_str() {
            "barChart" | "lineChart" | "areaChart" | "pieChart" | "doughnutChart" => {
                groups.push(group(element, host)?);
            }
            "catAx" | "valAx" | "dateAx" => axes.push(element),
            "layout" | "spPr" | "dTable" | "extLst" => {}
            // 3-D, scatter, bubble, radar, stock, surface, bar of pie…
            _ => return Err("charts"),
        }
    }
    if groups.is_empty() {
        return Err("charts");
    }
    // One category and one value axis; a secondary pair is not drawn.
    let pies = groups.iter().all(|g| matches!(g.kind, Kind::Pie { .. }));
    if !pies && axes.len() != 2 {
        return Err("charts");
    }
    if !pies && groups.iter().any(|g| matches!(g.kind, Kind::Pie { .. })) {
        return Err("charts");
    }
    // Bars drawn sideways cannot share their axes with lines or areas.
    let sideways = groups.iter().any(|g| {
        matches!(
            g.kind,
            Kind::Bar {
                horizontal: true,
                ..
            }
        )
    });
    if sideways
        && groups.iter().any(|g| {
            !matches!(
                g.kind,
                Kind::Bar {
                    horizontal: true,
                    ..
                }
            )
        })
    {
        return Err("charts");
    }
    let category_axis = axes
        .iter()
        .find(|a| a.name != "valAx")
        .map(|a| axis(a, host));
    let value_axis = axes
        .iter()
        .find(|a| a.name == "valAx")
        .map(|a| axis(a, host));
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
        legend,
        area: look(space.child("spPr"), host),
        plot: look(plot.child("spPr"), host),
        plot_layout: plot.child("layout").and_then(manual_layout),
        text,
        date1904: space.child_val("date1904").is_some_and(truthy),
        rounded: space.child_val("roundedCorners").is_some_and(truthy),
    })
}

fn group(element: &Element, host: &Host<'_>) -> Result<Group, &'static str> {
    let kind = match element.name.as_str() {
        "barChart" => Kind::Bar {
            horizontal: element.child_val("barDir") == Some("bar"),
            gap: number(element, "gapWidth").unwrap_or(150.0),
            overlap: number(element, "overlap").unwrap_or(0.0),
        },
        "lineChart" => Kind::Line,
        "areaChart" => Kind::Area,
        "pieChart" => Kind::Pie {
            hole: 0.0,
            first_angle: number(element, "firstSliceAng").unwrap_or(0.0),
        },
        _ => Kind::Pie {
            hole: number(element, "holeSize")
                .unwrap_or(50.0)
                .clamp(10.0, 90.0)
                / 100.0,
            first_angle: number(element, "firstSliceAng").unwrap_or(0.0),
        },
    };
    let grouping = match element.child_val("grouping") {
        Some("stacked") => Grouping::Stacked,
        Some("percentStacked") => Grouping::Percent,
        Some("clustered") => Grouping::Clustered,
        Some("standard") => Grouping::Standard,
        _ if matches!(kind, Kind::Bar { .. }) => Grouping::Clustered,
        _ => Grouping::Standard,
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
        markers: element.child_val("marker").is_none_or(truthy),
    })
}

fn series(element: &Element, host: &Host<'_>) -> Result<Series, &'static str> {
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
    let categories = element
        .child("cat")
        .map(|c| strings(c, host))
        .unwrap_or_default();
    let (values, format) = match element.child("val") {
        Some(v) => numbers(v, host),
        None => (Vec::new(), "General".to_string()),
    };
    if element.child("trendline").is_some() || element.child("errBars").is_some() {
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
    let points = element
        .elements()
        .filter(|e| e.name == "dPt")
        .filter_map(|p| {
            let idx = p.child_val("idx")?.parse().ok()?;
            Some((idx, look(p.child("spPr"), host)))
        })
        .collect();
    Ok(Series {
        name,
        index,
        categories,
        values,
        format,
        look: look(element.child("spPr"), host),
        points,
        marker,
        labels: element.child("dLbls").map(|l| labels(l, host)),
        smooth: element.child_val("smooth").is_some_and(truthy),
    })
}

/// Texts of a `c:tx`/`c:cat` reference or literal: the host's cells when
/// it has them, else the cache.
fn strings(container: &Element, host: &Host<'_>) -> Vec<String> {
    let Some(source) = container.elements().find(|e| {
        matches!(
            e.name.as_str(),
            "strRef" | "numRef" | "strLit" | "numLit" | "multiLvlStrRef"
        )
    }) else {
        return Vec::new();
    };
    if let (Some(formula), Some(cells)) = (source.child("f"), host.cells)
        && let Some(found) = cells(&formula.text())
    {
        return found.into_iter().map(|c| c.text).collect();
    }
    let cache = source
        .elements()
        .find(|e| {
            matches!(
                e.name.as_str(),
                "strCache" | "numCache" | "multiLvlStrCache"
            )
        })
        .unwrap_or(source);
    // Multi-level categories: the innermost level.
    let cache = cache.child("lvl").unwrap_or(cache);
    let format = cache.child("formatCode").map(|f| f.text());
    points(cache)
        .into_iter()
        .map(|p| p.map_or_else(String::new, |v| show_category(&v, format.as_deref())))
        .collect()
}

/// A date or number category in its format; text as it is.
fn show_category(value: &str, format: Option<&str>) -> String {
    match (value.parse::<f64>(), format) {
        (Ok(n), Some(code)) if code != "General" => crate::sheet::numfmt::number(n, code, false)
            .map(|s| s.text)
            .unwrap_or_else(|_| value.to_string()),
        _ => value.to_string(),
    }
}

/// Values of a `c:val` and their format code.
fn numbers(container: &Element, host: &Host<'_>) -> (Vec<Option<f64>>, String) {
    let Some(source) = container
        .elements()
        .find(|e| matches!(e.name.as_str(), "numRef" | "numLit"))
    else {
        return (Vec::new(), "General".to_string());
    };
    let cache = source.child("numCache").unwrap_or(source);
    let format = cache
        .child("formatCode")
        .map(|f| f.text())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| "General".to_string());
    if let (Some(formula), Some(cells)) = (source.child("f"), host.cells)
        && let Some(found) = cells(&formula.text())
    {
        let values = found.into_iter().map(|c| c.number).collect();
        return (values, format);
    }
    let values = points(cache)
        .into_iter()
        .map(|p| {
            p.and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
        })
        .collect();
    (values, format)
}

/// A cache's points by index (`c:ptCount` long), gaps as `None`.
fn points(cache: &Element) -> Vec<Option<String>> {
    let declared = cache
        .child_val("ptCount")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let found: Vec<(usize, String)> = cache
        .elements()
        .filter(|e| e.name == "pt")
        .filter_map(|p| Some((p.attr("idx")?.parse().ok()?, p.child("v")?.text())))
        .collect();
    let count = found
        .iter()
        .map(|(i, _)| i + 1)
        .max()
        .unwrap_or(0)
        .max(declared)
        .min(MAX_POINTS);
    let mut out = vec![None; count];
    for (i, v) in found {
        if i < count {
            out[i] = Some(v);
        }
    }
    out
}

/// Points kept per series: more is not a chart a page can show.
const MAX_POINTS: usize = 10_000;

fn axis(element: &Element, host: &Host<'_>) -> Axis {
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
        labels: element.child_val("tickLblPos") != Some("none"),
        between: element.child_val("crossBetween").map(|v| v == "between"),
        line: look(element.child("spPr"), host),
        text: text_style(element.child("txPr"), host),
        title: element
            .child("title")
            .map(|t| title(t, host))
            .filter(|t| !t.text.is_empty()),
    }
}

/// A title's text (empty when automatic) and style.
fn title(element: &Element, host: &Host<'_>) -> Title {
    let mut style = text_style(element.child("txPr"), host);
    let Some(tx) = element.child("tx") else {
        return Title {
            text: String::new(),
            style,
        };
    };
    let Some(rich) = tx.child("rich") else {
        // A title read from a cell.
        return Title {
            text: strings(tx, host).join(" "),
            style,
        };
    };
    let paragraph = rich.elements().find(|e| e.name == "p");
    let defaults = paragraph
        .and_then(|p| p.child("pPr"))
        .and_then(|p| p.child("defRPr"));
    style = style.with(&run_style(defaults, host));
    if let Some(first) = paragraph
        .and_then(|p| p.elements().find(|e| e.name == "r"))
        .and_then(|r| r.child("rPr"))
    {
        style = style.with(&run_style(Some(first), host));
    }
    let text = rich
        .elements()
        .filter(|e| e.name == "p")
        .map(|p| {
            p.elements()
                .filter(|e| matches!(e.name.as_str(), "r" | "fld"))
                .filter_map(|r| r.child("t"))
                .map(Element::text)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    Title { text, style }
}

/// The automatic title: the only series' name, else nothing.
fn automatic_title(groups: &[Group]) -> String {
    let series: Vec<&Series> = groups.iter().flat_map(|g| &g.series).collect();
    match series.as_slice() {
        [one] => one.name.clone(),
        _ => String::new(),
    }
}

fn labels(element: &Element, host: &Host<'_>) -> Labels {
    let flag = |name: &str| element.child_val(name).is_some_and(truthy);
    if element.child_val("delete").is_some_and(truthy) {
        return Labels::default();
    }
    Labels {
        value: flag("showVal"),
        percent: flag("showPercent"),
        category: flag("showCatName"),
        series: flag("showSerName"),
        position: element.child_val("dLblPos").map(str::to_string),
        format: element
            .child("numFmt")
            .and_then(|f| f.attr("formatCode"))
            .map(str::to_string),
        text: text_style(element.child("txPr"), host),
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

/// `c:txPr`: the first paragraph's default run properties and the body's rotation.
fn text_style(tx: Option<&Element>, host: &Host<'_>) -> TextStyle {
    let Some(tx) = tx else {
        return TextStyle::default();
    };
    let defaults = tx
        .elements()
        .find(|e| e.name == "p")
        .and_then(|p| p.child("pPr"))
        .and_then(|p| p.child("defRPr"));
    let mut style = run_style(defaults, host);
    style.rotation = tx
        .child("bodyPr")
        .and_then(|b| b.attr("rot"))
        .and_then(|r| r.parse::<f64>().ok())
        .filter(|r| r.abs() <= 5_400_000.0)
        .map(|r| r / 60_000.0);
    style
}

fn run_style(properties: Option<&Element>, host: &Host<'_>) -> TextStyle {
    let Some(p) = properties else {
        return TextStyle::default();
    };
    let flag = |name: &str| p.attr(name).map(truthy);
    TextStyle {
        size: p
            .attr("sz")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|s| s / 100.0)
            .filter(|s| *s > 0.0 && *s < 400.0),
        bold: flag("b"),
        italic: flag("i"),
        colour: fill(p, host).and_then(|f| match f {
            Fill::Solid(paint) => Some(paint),
            Fill::None => None,
        }),
        font: p
            .child("latin")
            .and_then(|l| l.attr("typeface"))
            .filter(|t| !t.is_empty())
            .and_then(|t| match t {
                "+mj-lt" => host.major.map(str::to_string),
                "+mn-lt" => host.minor.map(str::to_string),
                name => Some(name.to_string()),
            }),
        rotation: None,
    }
}

/// `c:spPr`: its fill and outline.
pub fn look(properties: Option<&Element>, host: &Host<'_>) -> Look {
    let Some(p) = properties else {
        return Look::default();
    };
    let stroke = p.child("ln").map(|ln| {
        let paint = fill(ln, host);
        Stroke {
            hidden: paint == Some(Fill::None),
            paint: match paint {
                Some(Fill::Solid(paint)) => Some(paint),
                _ => None,
            },
            width: ln
                .attr("w")
                .and_then(|w| w.parse::<f64>().ok())
                .map(|w| w / 12_700.0)
                .filter(|w| *w >= 0.0 && *w < 100.0),
            dashed: ln.child_val("prstDash").is_some_and(|d| d != "solid"),
        }
    });
    Look {
        fill: fill(p, host),
        stroke,
    }
}

/// The fill child of `container`: solid, none, or a gradient's first stop.
fn fill(container: &Element, host: &Host<'_>) -> Option<Fill> {
    container.elements().find_map(|e| match e.name.as_str() {
        "noFill" => Some(Fill::None),
        "solidFill" => colour::of(e, host.palette, None).map(Fill::Solid),
        "gradFill" => e
            .child("gsLst")
            .and_then(|l| l.elements().next())
            .and_then(|stop| colour::of(stop, host.palette, None))
            .map(Fill::Solid),
        "pattFill" => e
            .child("fgClr")
            .and_then(|c| colour::of(c, host.palette, None))
            .map(Fill::Solid),
        _ => None,
    })
}

fn number(element: &Element, name: &str) -> Option<f64> {
    element
        .child_val(name)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn truthy(value: &str) -> bool {
    matches!(value, "1" | "true" | "on")
}
