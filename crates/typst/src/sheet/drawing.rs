//! Charts on a worksheet: the anchors of its drawing part (`xdr:wsDr`)
//! read into [`SheetChart`]s, their place and size in points from the
//! columns and rows they span, and the cells their series refer to, read
//! after the workbook's formulas are computed (a rendered workbook's chart
//! caches are stale).

use std::collections::BTreeSet;
use std::sync::Arc;

use bloomcast_ooxml::{Package, TargetMode};

use super::formula::{Value, cell_ref};
use super::{Sheet, Workbook, numfmt};
use crate::chart::Cell;
use crate::xml::Element;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;

/// A cell corner and an offset from it, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub row: u32,
    pub col: u32,
    pub dx: f64,
    pub dy: f64,
}

/// Where a chart's frame ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
    /// `xdr:to`: another cell corner.
    To(Marker),
    /// `xdr:ext`: a size in points.
    Size(f64, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetChart {
    pub from: Marker,
    pub extent: Extent,
    pub part: String,
    pub xml: Arc<[u8]>,
}

/// The charts of the drawing `rel_id` of sheet part `sheet_part`; other
/// drawings (pictures, shapes, charts this backend cannot draw) go to
/// `unsupported`.
pub fn read(
    package: &Package,
    sheet_part: &str,
    rel_id: &str,
    unsupported: &mut BTreeSet<&'static str>,
) -> Vec<SheetChart> {
    let rels = internal_rels(package, sheet_part);
    let Some(drawing_part) = rels
        .iter()
        .find(|(id, _)| id == rel_id)
        .map(|(_, t)| t.clone())
    else {
        return Vec::new();
    };
    let Some(root) = package
        .part(&drawing_part)
        .and_then(|bytes| crate::xml::parse(&drawing_part, bytes).ok())
    else {
        unsupported.insert("drawings");
        return Vec::new();
    };
    let drawing_rels = internal_rels(package, &drawing_part);
    let mut charts = Vec::new();
    for anchor in root.elements() {
        let (from, extent) = match anchor.name.as_str() {
            "twoCellAnchor" => match (
                anchor.child("from").and_then(marker),
                anchor.child("to").and_then(marker),
            ) {
                (Some(from), Some(to)) => (from, Extent::To(to)),
                _ => continue,
            },
            "oneCellAnchor" => match (anchor.child("from").and_then(marker), size(anchor)) {
                (Some(from), Some((w, h))) => (from, Extent::Size(w, h)),
                _ => continue,
            },
            // Positioned from the sheet's corner, not by a cell.
            "absoluteAnchor" => {
                unsupported.insert("drawings");
                continue;
            }
            _ => continue,
        };
        let Some(frame) = anchor.child("graphicFrame") else {
            // Pictures, shapes, groups and connectors.
            if anchor
                .elements()
                .any(|e| matches!(e.name.as_str(), "pic" | "sp" | "grpSp" | "cxnSp"))
            {
                unsupported.insert("drawings");
            }
            continue;
        };
        let target = frame
            .child("graphic")
            .and_then(|g| g.child("graphicData"))
            .filter(|d| d.attr("uri").is_some_and(|u| u.ends_with("/chart")))
            .and_then(crate::chart::relationship)
            .and_then(|id| drawing_rels.iter().find(|(r, _)| r == id))
            .map(|(_, t)| t.clone());
        let Some(part) = target else {
            unsupported.insert("drawings");
            continue;
        };
        let Some(xml) = package.part(&part) else {
            unsupported.insert("charts");
            continue;
        };
        if let Err(feature) = crate::chart::check(&part, xml) {
            unsupported.insert(feature);
            continue;
        }
        charts.push(SheetChart {
            from,
            extent,
            xml: xml.into(),
            part,
        });
    }
    charts
}

fn internal_rels(package: &Package, part: &str) -> Vec<(String, String)> {
    package
        .relationships_of(part)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.mode == TargetMode::Internal)
        .map(|r| (r.id, r.target))
        .collect()
}

fn marker(element: &Element) -> Option<Marker> {
    let number = |name: &str| element.child(name).map(Element::text);
    Some(Marker {
        row: number("row")?.trim().parse().ok()?,
        col: number("col")?.trim().parse().ok()?,
        dx: emu(number("colOff").as_deref()),
        dy: emu(number("rowOff").as_deref()),
    })
}

fn size(anchor: &Element) -> Option<(f64, f64)> {
    let ext = anchor.child("ext")?;
    Some((emu(ext.attr("cx")), emu(ext.attr("cy"))))
}

fn emu(value: Option<&str>) -> f64 {
    value
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map_or(0.0, |v| (v / EMU_PER_POINT).clamp(0.0, 1e6))
}

/// Charts spanning more cells than this are not a printed sheet's.
const MAX_SPAN: u32 = 10_000;

/// The width and height of a chart in points, unscaled.
pub fn chart_size(sheet: &Sheet, chart: &SheetChart) -> (f64, f64) {
    match chart.extent {
        Extent::Size(w, h) => (w, h),
        Extent::To(to) => {
            let w = span(chart.from.col, to.col, |c| col_width(sheet, c)) - chart.from.dx + to.dx;
            let h = span(chart.from.row, to.row, |r| row_height(sheet, r)) - chart.from.dy + to.dy;
            (w.max(0.0), h.max(0.0))
        }
    }
}

/// The last row and column a chart covers.
pub fn chart_end(sheet: &Sheet, chart: &SheetChart) -> (u32, u32) {
    match chart.extent {
        Extent::To(to) => (to.row, to.col),
        Extent::Size(w, h) => {
            let walk = |start: u32, length: f64, size: &dyn Fn(u32) -> f64| {
                let mut at = start;
                let mut left = length;
                while left > size(at) && at < start + MAX_SPAN {
                    left -= size(at);
                    at += 1;
                }
                at
            };
            (
                walk(chart.from.row, h + chart.from.dy, &|r| row_height(sheet, r)),
                walk(chart.from.col, w + chart.from.dx, &|c| col_width(sheet, c)),
            )
        }
    }
}

/// Lengths of `from..to` (not `to` itself).
pub fn span(from: u32, to: u32, size: impl Fn(u32) -> f64) -> f64 {
    (from..to.min(from.saturating_add(MAX_SPAN)))
        .map(size)
        .sum()
}

pub fn col_width(sheet: &Sheet, col: u32) -> f64 {
    let props = sheet.col(col);
    if props.hidden { 0.0 } else { props.width }
}

pub fn row_height(sheet: &Sheet, row: u32) -> f64 {
    let props = sheet.row(row);
    if props.hidden {
        0.0
    } else {
        props.height.unwrap_or(sheet.default_row)
    }
}

/// The cells of a reference such as `Sheet1!$B$2:$B$5` (row by row), or
/// `None` when it is not a plain range of this workbook.
pub fn cells(book: &Workbook, current: usize, reference: &str) -> Option<Vec<Cell>> {
    let reference = reference.trim();
    let (sheet, range) = match reference.rsplit_once('!') {
        Some((name, range)) => {
            let name = name.trim_matches('\'').replace("''", "'");
            let index = book
                .sheets
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(&name))?;
            (index, range)
        }
        None => (current, reference),
    };
    let (start, end) = match range.split_once(':') {
        Some((a, b)) => (cell_ref(a)?, cell_ref(b)?),
        None => {
            let one = cell_ref(range)?;
            (one, one)
        }
    };
    let (top, bottom) = (start.0.min(end.0), start.0.max(end.0));
    let (left, right) = (start.1.min(end.1), start.1.max(end.1));
    if u64::from(bottom - top + 1) * u64::from(right - left + 1) > 100_000 {
        return None;
    }
    let sheet = &book.sheets[sheet];
    let mut out = Vec::new();
    for row in top..=bottom {
        for col in left..=right {
            out.push(cell(book, sheet, row, col));
        }
    }
    Some(out)
}

fn cell(book: &Workbook, sheet: &Sheet, row: u32, col: u32) -> Cell {
    let Some(found) = sheet.cells.get(&(row, col)) else {
        return Cell {
            text: String::new(),
            number: None,
        };
    };
    let code = &book.styles.format(found.style).number;
    match &found.value {
        Value::Number(n) => Cell {
            text: numfmt::number(*n, code, book.date1904)
                .map(|s| s.text)
                .unwrap_or_else(|_| numfmt::general(*n)),
            number: Some(*n),
        },
        Value::Text(t) => Cell {
            text: t.clone(),
            number: None,
        },
        Value::Bool(b) => Cell {
            text: if *b { "TRUE" } else { "FALSE" }.to_string(),
            number: Some(if *b { 1.0 } else { 0.0 }),
        },
        Value::Error(e) => Cell {
            text: (*e).to_string(),
            number: None,
        },
        Value::Empty => Cell {
            text: String::new(),
            number: None,
        },
    }
}
