//! Tables (`a:tbl`): grid widths, minimum row heights, merged cells,
//! cell margins, anchoring, fills and borders, from the cell properties
//! over the table style's parts (whole table, banded rows and columns,
//! first and last rows and columns) the table turns on.

use std::fmt::Write;

use super::emu;
use super::render::{Ctx, Render};
use super::shape::{Fill, truthy};
use super::text::TextStyle;
use crate::markup::pt;
use crate::xml::Element;

/// Styles PowerPoint knows without a definition: no fill, no lines.
const PLAIN_STYLES: [&str; 1] = ["{2D5ABB26-0587-4C30-8999-92F81FD0307C}"];
/// "No Style, Table Grid": thin black lines.
const GRID_STYLE: &str = "{5940675A-B579-460E-94D1-54222C63F5DA}";

/// Cell margins PowerPoint uses by default: 0.1" and 0.05".
const MARGIN_X: f64 = 7.2;
const MARGIN_Y: f64 = 3.6;

/// The rows and columns a style part covers.
#[derive(Debug, Clone, Copy)]
struct Region {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
}

impl<'a> Render<'a> {
    /// A table as a Typst `table`, laid out from its top-left.
    pub fn table(&mut self, ctx: Ctx<'a>, tbl: &'a Element) -> String {
        let widths: Vec<f64> = tbl
            .child("tblGrid")
            .map(|g| {
                g.elements()
                    .filter(|c| c.name == "gridCol")
                    .map(|c| emu(c.attr("w")).unwrap_or(0.0))
                    .collect()
            })
            .unwrap_or_default();
        let rows: Vec<&Element> = tbl.elements().filter(|e| e.name == "tr").collect();
        if widths.is_empty() || rows.is_empty() {
            return "box()".to_string();
        }
        let props = tbl.child("tblPr");
        let flag = |key: &str| truthy(props.and_then(|p| p.attr(key)));
        let style_id = props
            .and_then(|p| p.child("tableStyleId"))
            .map(|s| s.text().trim().to_string())
            .or_else(|| self.styles.default_table_style.clone());
        let style: Option<&'a Element> = match style_id.as_deref() {
            None => None,
            Some(id) if PLAIN_STYLES.contains(&id) => None,
            Some(id) => match self.styles.table_styles.get(id) {
                Some(s) => Some(s),
                None if id == GRID_STYLE => None,
                None => {
                    self.unsupported.insert("table-styles");
                    None
                }
            },
        };
        let grid = style_id.as_deref() == Some(GRID_STYLE);
        let (last_row, last_col) = (rows.len() - 1, widths.len() - 1);
        let base_lists: Vec<&'a Element> = self.styles.default_style.iter().collect();
        let mut cells = String::new();
        for (y, row) in rows.iter().enumerate() {
            let height = emu(row.attr("h")).unwrap_or(0.0);
            let mut x = 0;
            for cell in row.elements().filter(|e| e.name == "tc") {
                let here = x;
                x += 1;
                if here > last_col {
                    break;
                }
                if truthy(cell.attr("hMerge")) || truthy(cell.attr("vMerge")) {
                    continue;
                }
                let colspan = cell
                    .attr("gridSpan")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, last_col + 1 - here);
                let rowspan = cell
                    .attr("rowSpan")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, last_row + 1 - y);
                x = here + colspan;
                // Style parts in rising priority, with the region each covers.
                let mut parts: Vec<(&'a Element, Region)> = Vec::new();
                if let Some(style) = style {
                    let whole = Region {
                        top: 0,
                        left: 0,
                        bottom: last_row,
                        right: last_col,
                    };
                    let row_region = Region {
                        top: y,
                        left: 0,
                        bottom: y,
                        right: last_col,
                    };
                    let col_region = Region {
                        top: 0,
                        left: here,
                        bottom: last_row,
                        right: here,
                    };
                    let mut push = |name: &str, region: Region| {
                        if let Some(part) = style.child(name) {
                            parts.push((part, region));
                        }
                    };
                    push("wholeTbl", whole);
                    let header = usize::from(flag("firstRow"));
                    if flag("bandCol") {
                        let band = here.saturating_sub(usize::from(flag("firstCol")));
                        push(if band % 2 == 0 { "band1V" } else { "band2V" }, col_region);
                    }
                    if flag("bandRow") && y >= header && !(flag("lastRow") && y == last_row) {
                        let band = y - header;
                        push(if band % 2 == 0 { "band1H" } else { "band2H" }, row_region);
                    }
                    if flag("lastCol") && here + colspan - 1 == last_col {
                        push("lastCol", col_region);
                    }
                    if flag("firstCol") && here == 0 {
                        push("firstCol", col_region);
                    }
                    if flag("lastRow") && y + rowspan - 1 == last_row {
                        push("lastRow", row_region);
                    }
                    if flag("firstRow") && y == 0 {
                        push("firstRow", row_region);
                    }
                }
                let spot = Region {
                    top: y,
                    left: here,
                    bottom: y + rowspan - 1,
                    right: here + colspan - 1,
                };
                let markup = self.cell(ctx, cell, &parts, spot, height, grid, &base_lists);
                let _ = writeln!(
                    cells,
                    "table.cell(x: {here}, y: {y}{}{}{markup},",
                    if colspan > 1 {
                        format!(", colspan: {colspan}")
                    } else {
                        String::new()
                    },
                    if rowspan > 1 {
                        format!(", rowspan: {rowspan}")
                    } else {
                        String::new()
                    },
                );
            }
        }
        let background = match props.and_then(|p| {
            p.elements()
                .find(|e| e.name == "solidFill" || e.name == "gradFill")
        }) {
            Some(fill) => match self.fill_element(ctx, fill, None) {
                Fill::Paint(p) => format!(", fill: {p}"),
                _ => String::new(),
            },
            None => String::new(),
        };
        format!(
            "table(columns: ({}), inset: 0pt, stroke: none{background},\n{cells})",
            widths.iter().map(|w| pt(*w)).collect::<Vec<_>>().join(", ")
                + if widths.len() == 1 { "," } else { "" }
        )
    }

    /// A cell's arguments and content: `, fill: …, stroke: …)[…]`.
    #[allow(clippy::too_many_arguments)]
    fn cell(
        &mut self,
        ctx: Ctx<'a>,
        cell: &'a Element,
        parts: &[(&'a Element, Region)],
        spot: Region,
        height: f64,
        grid: bool,
        base_lists: &[&'a Element],
    ) -> String {
        let props = cell.child("tcPr");
        let mut args = String::new();
        // Fill: the cell's own, else the last style part with one.
        let own_fill = props.and_then(|p| {
            p.elements().find(|e| {
                matches!(
                    e.name.as_str(),
                    "noFill" | "solidFill" | "gradFill" | "pattFill"
                )
            })
        });
        let fill = match own_fill {
            Some(f) => self.fill_element(ctx, f, None),
            None => parts
                .iter()
                .rev()
                .find_map(|(part, _)| self.style_fill(ctx, part))
                .unwrap_or(Fill::None),
        };
        if let Fill::Paint(p) = fill {
            let _ = write!(args, ", fill: {p}");
        }
        // Borders, side by side.
        let mut strokes = Vec::new();
        for (side, own, outer, inner) in [
            ("left", "lnL", "left", "insideV"),
            ("right", "lnR", "right", "insideV"),
            ("top", "lnT", "top", "insideH"),
            ("bottom", "lnB", "bottom", "insideH"),
        ] {
            let edge = if let Some(line) = props.and_then(|p| p.child(own)) {
                self.stroke(ctx, Some(line), None)
            } else {
                let mut found = None;
                for (part, region) in parts.iter().rev() {
                    let at_edge = match side {
                        "left" => spot.left == region.left,
                        "right" => spot.right == region.right,
                        "top" => spot.top == region.top,
                        _ => spot.bottom == region.bottom,
                    };
                    let name = if at_edge { outer } else { inner };
                    if let Some(border) = part
                        .child("tcStyle")
                        .and_then(|s| s.child("tcBdr"))
                        .and_then(|b| b.child(name))
                    {
                        found = Some(self.style_line(ctx, border));
                        break;
                    }
                }
                found
                    .flatten()
                    .or_else(|| grid.then(|| "0.75pt + black".to_string()))
            };
            if let Some(edge) = edge {
                strokes.push(format!("{side}: {edge}"));
            }
        }
        if !strokes.is_empty() {
            let _ = write!(args, ", stroke: ({})", strokes.join(", "));
        }
        let margin =
            |key: &str, default: f64| emu(props.and_then(|p| p.attr(key))).unwrap_or(default);
        let (left, right) = (margin("marL", MARGIN_X), margin("marR", MARGIN_X));
        let (top, bottom) = (margin("marT", MARGIN_Y), margin("marB", MARGIN_Y));
        let anchor = match props.and_then(|p| p.attr("anchor")) {
            Some("ctr") => "horizon",
            Some("b") => "bottom",
            _ => "top",
        };
        if props
            .and_then(|p| p.attr("vert"))
            .is_some_and(|v| v != "horz")
        {
            self.unsupported.insert("vertical-text");
        }
        let _ = write!(
            args,
            ", inset: (left: {}, right: {}, top: {}, bottom: {}), align: left + {anchor})",
            pt(left),
            pt(right),
            pt(top),
            pt(bottom)
        );
        // Text: the style parts' text properties, then the cell's own.
        let mut style = TextStyle {
            lists: base_lists.to_vec(),
            bodies: Vec::new(),
            font: None,
            colour: None,
            base: !base_lists.is_empty(),
            bold: None,
            italic: None,
        };
        for (part, _) in parts {
            if let Some(text) = part.child("tcTxStyle") {
                let on = |key: &str| text.attr(key).map(|v| v == "on");
                style.bold = on("b").or(style.bold);
                style.italic = on("i").or(style.italic);
                // The font reference's colour, then the part's own one.
                if let Some(font) = text.child("fontRef") {
                    if let Some(c) = self.colour(ctx, font, None) {
                        style.colour = Some(c);
                    }
                    style.font = match font.attr("idx") {
                        Some("major") => ctx.slide.design.major.clone(),
                        _ => ctx.slide.design.minor.clone(),
                    };
                }
                if let Some(c) = self.colour(ctx, text, None) {
                    style.colour = Some(c);
                }
            }
        }
        let paragraphs: Vec<&Element> = cell
            .child("txBody")
            .map(|t| t.elements().filter(|e| e.name == "p").collect())
            .unwrap_or_default();
        let content = self.paragraphs(ctx, &paragraphs, &style, (1.0, 0.0), true);
        // The row is at least as tall as PowerPoint stored it.
        let strut = (height - top - bottom).max(0.0);
        format!(
            "{args}[#grid(columns: (0pt, 1fr), box(height: {}), block(width: 100%)[{content}])]",
            pt(strut)
        )
    }

    /// A table style part's fill (`tcStyle/fill` or `fillRef`).
    fn style_fill(&mut self, ctx: Ctx<'a>, part: &Element) -> Option<Fill> {
        let style = part.child("tcStyle")?;
        if let Some(fill) = style.child("fill").and_then(|f| f.elements().next()) {
            return Some(self.fill_element(ctx, fill, None));
        }
        let reference = style.child("fillRef")?;
        let colour = self.colour(ctx, reference, None);
        Some(match colour {
            Some(c) => Fill::Paint(c.markup()),
            None => Fill::None,
        })
    }

    /// A style border (`a:ln` or `a:lnRef` inside a `tcBdr` side).
    fn style_line(&mut self, ctx: Ctx<'a>, side: &Element) -> Option<String> {
        if let Some(line) = side.child("ln") {
            return self.stroke(ctx, Some(line), None);
        }
        let reference = side.child("lnRef")?;
        let wrapper = Element {
            name: "style".to_string(),
            attrs: Vec::new(),
            children: vec![crate::xml::Node::Element(reference.clone())],
        };
        self.stroke(ctx, None, Some(&wrapper))
    }
}
