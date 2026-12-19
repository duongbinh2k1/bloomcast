//! A worksheet's drawing part (`xdr:wsDr`): its anchors read into
//! [`SheetDrawing`]s (charts, and pictures, shapes, groups and connectors
//! drawn by the DrawingML shape renderer of `slides`), their place and size
//! in points from the columns and rows they span, and the cells chart
//! series refer to, read after the workbook's formulas are computed (a
//! rendered workbook's chart caches are stale).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bloomcast_ooxml::{Package, TargetMode};

use super::formula::{Value, cell_ref};
use super::{Sheet, Workbook, numfmt};
use crate::chart::Cell;
use crate::parse::media::{IMAGE_FORMATS, METAFILE_FORMATS};
use crate::slides::Layer;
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

/// Where a drawing's frame ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
    /// `xdr:to`: another cell corner.
    To(Marker),
    /// `xdr:ext`: a size in points.
    Size(f64, f64),
}

/// Something drawn over a sheet's cells.
#[derive(Debug, Clone)]
pub struct SheetDrawing {
    pub from: Marker,
    pub extent: Extent,
    pub content: Content,
}

#[derive(Debug, Clone)]
pub enum Content {
    Chart {
        part: String,
        xml: Arc<[u8]>,
    },
    /// Anchor `anchor` of the drawing part: a picture, shape, group or
    /// connector.
    Objects {
        part: Arc<DrawingPart>,
        anchor: usize,
    },
}

/// A drawing part with its relationships and the pictures they point at.
#[derive(Debug)]
pub struct DrawingPart {
    pub layer: Layer,
    pub media: BTreeMap<String, Arc<[u8]>>,
}

impl DrawingPart {
    /// The anchor element `index` of the part.
    pub fn anchor(&self, index: usize) -> Option<&Element> {
        self.layer.root.elements().nth(index)
    }
}

/// The drawings of the drawing `rel_id` of sheet part `sheet_part`; what
/// this backend cannot draw goes to `unsupported`.
pub fn read(
    package: &Package,
    sheet: &Sheet,
    sheet_part: &str,
    rel_id: &str,
    unsupported: &mut BTreeSet<&'static str>,
) -> Vec<SheetDrawing> {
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
    let mut drawings = Vec::new();
    let mut objects = Vec::new();
    for (index, anchor) in root.elements().enumerate() {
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
            // Placed from the sheet's corner: found among the cells.
            "absoluteAnchor" => match (anchor.child("pos"), size(anchor)) {
                (Some(pos), Some((w, h))) => (
                    locate(sheet, emu(pos.attr("x")), emu(pos.attr("y"))),
                    Extent::Size(w, h),
                ),
                _ => continue,
            },
            _ => continue,
        };
        // Not printed (`Print object` turned off).
        if anchor
            .child("clientData")
            .is_some_and(|c| matches!(c.attr("fPrintsWithSheet"), Some("0" | "false")))
        {
            continue;
        }
        let Some(frame) = anchor.child("graphicFrame") else {
            if anchor
                .elements()
                .any(|e| matches!(e.name.as_str(), "pic" | "sp" | "grpSp" | "cxnSp"))
            {
                objects.push((from, extent, index));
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
        drawings.push(SheetDrawing {
            from,
            extent,
            content: Content::Chart {
                xml: xml.into(),
                part,
            },
        });
    }
    if !objects.is_empty() {
        // The pictures the part's relationships point at.
        let media = drawing_rels
            .iter()
            .filter(|(_, target)| {
                target.rsplit_once('.').is_some_and(|(_, ext)| {
                    let ext = ext.to_ascii_lowercase();
                    IMAGE_FORMATS.contains(&ext.as_str())
                        || METAFILE_FORMATS.contains(&ext.as_str())
                })
            })
            .filter_map(|(_, target)| Some((target.clone(), package.part(target)?.into())))
            .collect();
        let part = Arc::new(DrawingPart {
            layer: Layer::new(drawing_part, root, drawing_rels.into_iter().collect()),
            media,
        });
        drawings.extend(
            objects
                .into_iter()
                .map(|(from, extent, anchor)| SheetDrawing {
                    from,
                    extent,
                    content: Content::Objects {
                        part: Arc::clone(&part),
                        anchor,
                    },
                }),
        );
    }
    drawings
}

/// The cell corner `x`, `y` points from the sheet's top-left corner falls
/// in, and the offset from it.
fn locate(sheet: &Sheet, x: f64, y: f64) -> Marker {
    let walk = |length: f64, size: &dyn Fn(u32) -> f64| {
        let (mut at, mut left) = (0, length);
        while left >= size(at) && at < MAX_SPAN {
            left -= size(at);
            at += 1;
        }
        (at, left.max(0.0))
    };
    let (col, dx) = walk(x, &|c| col_width(sheet, c));
    let (row, dy) = walk(y, &|r| row_height(sheet, r));
    Marker { row, col, dx, dy }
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

/// Drawings spanning more cells than this are not a printed sheet's.
const MAX_SPAN: u32 = 10_000;

/// The width and height of a drawing in points, unscaled.
pub fn size_of(sheet: &Sheet, chart: &SheetDrawing) -> (f64, f64) {
    match chart.extent {
        Extent::Size(w, h) => (w, h),
        Extent::To(to) => {
            let w = span(chart.from.col, to.col, |c| col_width(sheet, c)) - chart.from.dx + to.dx;
            let h = span(chart.from.row, to.row, |r| row_height(sheet, r)) - chart.from.dy + to.dy;
            (w.max(0.0), h.max(0.0))
        }
    }
}

/// The last row and column a drawing covers.
pub fn end_of(sheet: &Sheet, chart: &SheetDrawing) -> (u32, u32) {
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
