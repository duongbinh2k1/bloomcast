//! XLSX package → `Workbook`: sheets in workbook order, shared strings,
//! styles, defined names, and per sheet the cells, sizes, merges,
//! conditional formats and page setup.

use std::collections::HashMap;

use bloomcast_ooxml::{Limits, Package, TargetMode};

use super::formula::{self, Value};
use super::numfmt;
use super::style::Styles;
use super::{
    Area, Cell, ColProps, Conditional, Page, RowProps, Rule, RuleKind, Run, Sheet, Workbook,
};
use crate::Error;
use crate::drawingml::{Design, Theme};
use crate::fonts::FontSet;
use crate::xml::{self, Element};

/// Rows and columns Excel allows.
const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;
/// Most text all the cells of a workbook may hold, shared strings counted
/// once per cell: a 1 MB string shared by 12,000 cells would otherwise
/// become 12 GB.
pub const MAX_CELL_TEXT_BYTES: usize = 64 << 20;

pub fn workbook(xlsx: &[u8], fonts: &FontSet) -> Result<Workbook, Error> {
    let package =
        Package::read(xlsx, &Limits::default()).map_err(|e| Error::Package(e.to_string()))?;
    let main = package
        .main_document()
        .map_err(|e| Error::Package(e.to_string()))?;
    let root = part(&package, &main)?.ok_or_else(|| Error::Malformed {
        part: main.clone(),
        message: "missing workbook part".to_string(),
    })?;
    let rels: Vec<_> = package
        .relationships_of(&main)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.mode == TargetMode::Internal)
        .collect();
    let target = |kind: &str| {
        rels.iter()
            .find(|r| r.rel_type.ends_with(kind))
            .map(|r| r.target.clone())
    };
    let theme = match target("/theme") {
        Some(t) => part(&package, &t)?,
        None => None,
    };
    let design = Design::read(theme.as_ref(), None);
    let theme = Theme::read(theme.as_ref());
    let styles = match target("/styles") {
        Some(t) => part(&package, &t)?,
        None => None,
    };
    let styles = Styles::read(styles.as_ref(), &theme);
    // Shapes take the theme's fonts; without a theme, the workbook's.
    let mut design = design;
    let default_font = styles.default_font().name.clone();
    design.major = design.major.or_else(|| default_font.clone());
    design.minor = design.minor.or(default_font);
    let strings = match target("/sharedStrings") {
        Some(t) => part(&package, &t)?
            .map(|root| shared_strings(&root))
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let mut book = Workbook {
        date1904: root
            .child("workbookPr")
            .and_then(|p| p.attr("date1904"))
            .is_some_and(|v| v == "1" || v == "true"),
        ..Workbook::default()
    };
    if styles.patterned {
        book.approximations.insert("pattern-fills");
    }
    let mdw = max_digit_width(&styles, fonts);
    let mut text_bytes = 0;
    let sheet_list: Vec<&Element> = root
        .child("sheets")
        .map(|s| s.elements().filter(|e| e.name == "sheet").collect())
        .unwrap_or_default();
    for entry in sheet_list {
        let name = entry.attr("name").unwrap_or_default().to_string();
        let visible = !matches!(entry.attr("state"), Some("hidden" | "veryHidden"));
        let id = entry.attr("id").unwrap_or_default();
        let Some(rel) = rels.iter().find(|r| r.id == id) else {
            continue;
        };
        if !rel.rel_type.ends_with("/worksheet") {
            // Chart sheets and dialog sheets.
            if visible {
                book.unsupported.insert("drawings");
            }
            continue;
        }
        let Some(xml) = part(&package, &rel.target)? else {
            continue;
        };
        let mut reader = SheetReader {
            book: &mut book,
            styles: &styles,
            strings: &strings,
            mdw,
            masters: HashMap::new(),
            followers: Vec::new(),
            text_bytes: &mut text_bytes,
        };
        let mut sheet = reader.sheet(&xml, name, visible);
        if text_bytes > MAX_CELL_TEXT_BYTES {
            return Err(Error::Package(format!(
                "safety limit: the cells hold more than {} MiB of text",
                MAX_CELL_TEXT_BYTES >> 20
            )));
        }
        tables(
            &package,
            &xml,
            &rel.target,
            book.sheets.len(),
            &mut book.tables,
        )?;
        if visible && let Some(id) = xml.child("drawing").and_then(|d| d.attr("id")) {
            sheet.drawings =
                super::drawing::read(&package, &sheet, &rel.target, id, &mut book.unsupported);
        }
        book.sheets.push(sheet);
    }
    book.styles = styles;
    book.theme = theme;
    book.design = std::sync::Arc::new(design);
    defined_names(&root, &mut book);
    Ok(book)
}

/// Most tables a workbook may define.
const MAX_TABLES: usize = 10_000;

/// The tables of a worksheet (`<tableParts>`), for table references.
fn tables(
    package: &Package,
    sheet: &Element,
    sheet_part: &str,
    index: usize,
    out: &mut Vec<formula::Table>,
) -> Result<(), Error> {
    let Some(parts) = sheet.child("tableParts") else {
        return Ok(());
    };
    let rels = package.relationships_of(sheet_part).unwrap_or_default();
    for id in parts.elements().filter_map(|t| t.attr("id")) {
        if out.len() >= MAX_TABLES {
            break;
        }
        let Some(rel) = rels
            .iter()
            .find(|r| r.id == id && r.mode == TargetMode::Internal)
        else {
            continue;
        };
        let Some(root) = part(package, &rel.target)? else {
            continue;
        };
        if let Some(table) = table(&root, index) {
            out.push(table);
        }
    }
    Ok(())
}

fn table(root: &Element, sheet: usize) -> Option<formula::Table> {
    let name = root.attr("displayName").or_else(|| root.attr("name"))?;
    let (a, b) = root.attr("ref")?.split_once(':')?;
    let (r0, c0) = formula::cell_ref(a)?;
    let (r1, c1) = formula::cell_ref(b)?;
    let count = |attr: &str, default: u32| {
        root.attr(attr)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
            .min(1)
    };
    let columns: Vec<String> = root
        .child("tableColumns")
        .map(|c| {
            c.elements()
                .filter(|e| e.name == "tableColumn")
                .map(|e| unescape(e.attr("name").unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    Some(formula::Table {
        name: name.to_string(),
        sheet,
        rows: (r0.min(r1), r0.max(r1)),
        cols: (c0.min(c1), c0.max(c1)),
        header_rows: count("headerRowCount", 1),
        totals_rows: count("totalsRowCount", 0),
        columns,
        filtered: root.child("autoFilter").is_some_and(filters),
    })
}

/// Whether an `<autoFilter>` filters a column: rows it leaves hidden are
/// filtered out rather than hidden by hand.
fn filters(filter: &Element) -> bool {
    filter.elements().any(|e| e.name == "filterColumn")
}

/// `_x000A_` escapes in table column names (line breaks in headers).
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let code = rest.get(at + 2..at + 6);
        match code
            .filter(|_| rest.get(at + 6..at + 7) == Some("_"))
            .and_then(|c| u32::from_str_radix(c, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.push(c);
                rest = &rest[at + 7..];
            }
            None => {
                out.push_str("_x");
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn part(package: &Package, name: &str) -> Result<Option<Element>, Error> {
    package
        .part(name)
        .map(|bytes| xml::parse(name, bytes))
        .transpose()
}

/// Excel's maximum digit width of the default font, in pixels at 96 dpi:
/// the unit of column widths.
fn max_digit_width(styles: &Styles, fonts: &FontSet) -> f64 {
    let font = styles.default_font();
    let (family, _) = fonts.resolve(font.name.as_deref());
    let em = ('0'..='9')
        .filter_map(|d| fonts.advance(&family, false, &d.to_string()))
        .fold(0.0_f64, f64::max);
    let px = (em * font.size * 96.0 / 72.0).round();
    if px >= 1.0 { px } else { 7.0 }
}

/// A column width in characters → points, as Excel rounds it to pixels.
fn column_points(width: f64, mdw: f64) -> f64 {
    let px = (((256.0 * width + (128.0 / mdw).trunc()) / 256.0) * mdw).trunc();
    px * 0.75
}

#[derive(Debug, Clone, Default)]
struct Shared {
    text: String,
    runs: Option<Vec<Run>>,
}

fn shared_strings(root: &Element) -> Vec<Shared> {
    root.elements()
        .filter(|e| e.name == "si")
        .map(string_item)
        .collect()
}

/// A shared string (`si`) or inline string (`is`): plain text or runs.
fn string_item(si: &Element) -> Shared {
    let runs: Vec<Run> = si
        .elements()
        .filter(|e| e.name == "r")
        .map(|r| Run {
            text: r.child("t").map(Element::text).unwrap_or_default(),
            props: r.child("rPr").cloned(),
        })
        .collect();
    if runs.is_empty() {
        return Shared {
            text: si.child("t").map(Element::text).unwrap_or_default(),
            runs: None,
        };
    }
    Shared {
        text: runs.iter().map(|r| r.text.as_str()).collect(),
        runs: (runs.len() > 1 || runs.iter().any(|r| r.props.is_some())).then_some(runs),
    }
}

fn defined_names(root: &Element, book: &mut Workbook) {
    let Some(names) = root.child("definedNames") else {
        return;
    };
    for name in names.elements().filter(|e| e.name == "definedName") {
        let Some(label) = name.attr("name") else {
            continue;
        };
        let text = name.text();
        let local: Option<usize> = name.attr("localSheetId").and_then(|v| v.parse().ok());
        match label {
            "_xlnm.Print_Area" => {
                if let Some(sheet) = local.and_then(|i| book.sheets.get_mut(i)) {
                    sheet.print_areas = text
                        .split(',')
                        .filter_map(|a| Area::parse(strip_sheet(a)))
                        .collect();
                }
            }
            "_xlnm.Print_Titles" => {
                if let Some(sheet) = local.and_then(|i| book.sheets.get_mut(i)) {
                    for part in text.split(',') {
                        let range = strip_sheet(part).replace('$', "");
                        let (a, b) = range.split_once(':').unwrap_or((&range, &range));
                        match (a.parse::<u32>(), b.parse::<u32>()) {
                            (Ok(a), Ok(b)) if a >= 1 && b >= 1 => {
                                sheet.title_rows = Some((a.min(b) - 1, a.max(b) - 1));
                            }
                            _ => {
                                book.approximations.insert("title-columns");
                            }
                        }
                    }
                }
            }
            label if label.starts_with("_xlnm.") => {}
            label => {
                book.names
                    .insert((label.to_lowercase(), local), text.trim().to_string());
            }
        }
    }
}

/// A reason cut to 80 characters, as it may quote a whole formula.
fn shorten(reason: &str) -> String {
    match reason.char_indices().nth(80) {
        Some((at, _)) => format!("{}…", &reason[..at]),
        None => reason.to_string(),
    }
}

/// `'Sheet 1'!$A$1:$B$2` → `$A$1:$B$2`.
fn strip_sheet(text: &str) -> &str {
    text.trim().rsplit_once('!').map_or(text.trim(), |(_, r)| r)
}

struct SheetReader<'a> {
    book: &'a mut Workbook,
    styles: &'a Styles,
    strings: &'a [Shared],
    mdw: f64,
    /// Shared formulas of the sheet being read: masters by `si`, with their
    /// cell and text, and the cells that follow them.
    masters: HashMap<String, (u32, u32, String)>,
    followers: Vec<(String, u32, u32)>,
    /// Text in the cells read so far, across sheets (see
    /// [`MAX_CELL_TEXT_BYTES`]); past it, text is no longer copied.
    text_bytes: &'a mut usize,
}

impl SheetReader<'_> {
    fn sheet(&mut self, root: &Element, name: String, visible: bool) -> Sheet {
        let format = root.child("sheetFormatPr");
        let base_width: f64 = format
            .and_then(|f| f.attr("baseColWidth"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(8.0);
        let default_width = format
            .and_then(|f| f.attr("defaultColWidth"))
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| {
                // Base width plus the cell margins, in characters.
                let px = (base_width * self.mdw + 5.0).trunc();
                (px / self.mdw * 256.0).trunc() / 256.0
            });
        let mut sheet = Sheet {
            name,
            visible,
            default_col: column_points(default_width, self.mdw),
            default_row: format
                .and_then(|f| f.attr("defaultRowHeight"))
                .and_then(|v| v.parse().ok())
                .filter(|h: &f64| *h > 0.0)
                .unwrap_or_else(|| (self.styles.default_font().size * 1.36 / 0.75).round() * 0.75),
            ..Sheet::default()
        };
        sheet.filter = root
            .child("autoFilter")
            .filter(|f| filters(f))
            .and_then(|f| f.attr("ref"))
            .and_then(Area::parse)
            .map(|a| (a.top, a.bottom));
        if let Some(cols) = root.child("cols") {
            for col in cols.elements().filter(|e| e.name == "col") {
                let min: u32 = col.attr("min").and_then(|v| v.parse().ok()).unwrap_or(1);
                let max: u32 = col.attr("max").and_then(|v| v.parse().ok()).unwrap_or(min);
                let width = col
                    .attr("width")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map_or(sheet.default_col, |w| column_points(w, self.mdw));
                let hidden = col.attr("hidden").is_some_and(truthy) || width <= 0.0;
                for c in min.max(1)..=max.min(MAX_COL + 1) {
                    sheet.cols.insert(c - 1, ColProps { width, hidden });
                }
            }
        }
        if let Some(data) = root.child("sheetData") {
            self.rows(data, &mut sheet);
        }
        if let Some(merges) = root.child("mergeCells") {
            sheet.merges = merges
                .elements()
                .filter_map(|m| Area::parse(m.attr("ref")?))
                .collect();
        }
        for cf in root
            .elements()
            .filter(|e| e.name == "conditionalFormatting")
        {
            self.conditional(cf, &mut sheet);
        }
        sheet.page = self.page(root);
        for (name, target) in [
            ("rowBreaks", &mut sheet.row_breaks),
            ("colBreaks", &mut sheet.col_breaks),
        ] {
            if let Some(breaks) = root.child(name) {
                for brk in breaks.elements().filter(|e| e.name == "brk") {
                    if let Some(id) = brk.attr("id").and_then(|v| v.parse::<u32>().ok()) {
                        // A break after row (column) `id`, one-based.
                        target.insert(id);
                    }
                }
            }
        }
        if let Some(hf) = root.child("headerFooter") {
            if hf.attr("differentFirst").is_some_and(truthy)
                || hf.attr("differentOddEven").is_some_and(truthy)
            {
                self.unsupported(visible, "header-variants");
            }
            sheet.header = hf.child("oddHeader").map(Element::text);
            sheet.footer = hf.child("oddFooter").map(Element::text);
        }
        if visible {
            if root.child("legacyDrawingHF").is_some() {
                self.book.unsupported.insert("header-fields");
            }
            if root
                .child("tableParts")
                .is_some_and(|t| t.elements().next().is_some())
            {
                self.book.unsupported.insert("table-styles");
            }
            if root
                .child("printOptions")
                .and_then(|p| p.attr("headings"))
                .is_some_and(truthy)
            {
                self.book.unsupported.insert("headings");
            }
        }
        sheet
    }

    fn unsupported(&mut self, visible: bool, feature: &'static str) {
        if visible {
            self.book.unsupported.insert(feature);
        }
    }

    fn rows(&mut self, data: &Element, sheet: &mut Sheet) {
        let mut next_row = 0u32;
        for row in data.elements().filter(|e| e.name == "row") {
            let index = row
                .attr("r")
                .and_then(|v| v.parse::<u32>().ok())
                .and_then(|r| r.checked_sub(1))
                .unwrap_or(next_row)
                .min(MAX_ROW);
            next_row = index + 1;
            let height = row.attr("ht").and_then(|v| v.parse::<f64>().ok());
            sheet.rows.insert(
                index,
                RowProps {
                    height,
                    custom: row.attr("customHeight").is_some_and(truthy),
                    hidden: row.attr("hidden").is_some_and(truthy),
                },
            );
            let mut next_col = 0u32;
            for c in row.elements().filter(|e| e.name == "c") {
                let col = c
                    .attr("r")
                    .and_then(formula::cell_ref)
                    .map_or(next_col, |(_, col)| col)
                    .min(MAX_COL);
                next_col = col + 1;
                let cell = self.cell(c, index, col, sheet.visible);
                sheet.cells.insert((index, col), cell);
            }
        }
        self.shared_formulas(sheet);
    }

    fn cell(&mut self, c: &Element, row: u32, col: u32, visible: bool) -> Cell {
        let style = c.attr("s").and_then(|v| v.parse().ok()).unwrap_or(0);
        let raw = c.child("v").map(Element::text);
        let mut runs = None;
        let value = match c.attr("t") {
            Some("s") => {
                let shared = raw
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .and_then(|i| self.strings.get(i));
                *self.text_bytes = self
                    .text_bytes
                    .saturating_add(shared.map_or(0, |s| s.text.len()));
                let shared = shared
                    .filter(|_| *self.text_bytes <= MAX_CELL_TEXT_BYTES)
                    .cloned()
                    .unwrap_or_default();
                runs = shared.runs;
                Value::Text(shared.text)
            }
            Some("inlineStr") => {
                let shared = c.child("is").map(string_item).unwrap_or_default();
                runs = shared.runs;
                Value::Text(shared.text)
            }
            Some("str") => Value::Text(raw.unwrap_or_default()),
            Some("b") => Value::Bool(raw.is_some_and(|v| v.trim() == "1")),
            Some("e") => Value::Error(error(raw.as_deref().unwrap_or("#N/A"))),
            Some("d") => {
                let raw = raw.unwrap_or_default();
                match numfmt::serial(&raw, self.book.date1904) {
                    Some(serial) => Value::Number(serial),
                    None => {
                        self.unsupported(visible, "number-formats");
                        Value::Text(raw)
                    }
                }
            }
            _ => match raw {
                Some(v) if !v.trim().is_empty() => v
                    .trim()
                    .parse::<f64>()
                    .map_or(Value::Text(v), Value::Number),
                _ => Value::Empty,
            },
        };
        let formula = c.child("f").and_then(|f| {
            let text = f.text();
            match f.attr("t") {
                // Followers get their text from the shared formula's master.
                Some("shared") if text.trim().is_empty() => {
                    let si = f.attr("si")?.to_string();
                    Some(Pending::Follower(si))
                }
                Some("shared") => Some(Pending::Master(
                    f.attr("si").unwrap_or_default().to_string(),
                    text,
                )),
                Some("dataTable") => Some(Pending::Unsupported),
                _ if text.trim().is_empty() => None,
                _ => Some(Pending::Plain(text)),
            }
        });
        let parsed = match formula {
            None => None,
            Some(Pending::Plain(text)) => self.parse_formula(&text),
            Some(Pending::Master(si, text)) => {
                let parsed = self.parse_formula(&text);
                self.masters.insert(si, (row, col, text));
                parsed
            }
            Some(Pending::Follower(si)) => {
                self.followers.push((si, row, col));
                None
            }
            Some(Pending::Unsupported) => {
                if visible {
                    self.book
                        .formula_problem("data table (What-If Analysis)".to_string());
                }
                None
            }
        };
        Cell {
            style,
            value,
            formula: parsed,
            runs,
        }
    }

    /// A formula moved by `shift`; one that cannot be read makes the
    /// workbook unsupported (even in a hidden sheet, which may feed a
    /// printed one).
    fn parse_shifted(&mut self, text: &str, shift: (i64, i64)) -> Option<formula::Expr> {
        match formula::parse(text, shift) {
            Ok(parsed) => Some(parsed),
            Err(formula::Unsupported(reason)) => {
                self.book.formula_problem(shorten(&reason));
                None
            }
        }
    }

    fn parse_formula(&mut self, text: &str) -> Option<formula::Expr> {
        self.parse_shifted(text, (0, 0))
    }

    /// Gives each follower of a shared formula the master's formula, its
    /// relative references moved.
    fn shared_formulas(&mut self, sheet: &mut Sheet) {
        let masters = std::mem::take(&mut self.masters);
        let followers = std::mem::take(&mut self.followers);
        for (si, row, col) in followers {
            let Some((r0, c0, text)) = masters.get(&si) else {
                self.book
                    .formula_problem("shared formula without its first cell".to_string());
                continue;
            };
            let shift = (
                i64::from(row) - i64::from(*r0),
                i64::from(col) - i64::from(*c0),
            );
            let parsed = self.parse_shifted(text, shift);
            if let Some(cell) = sheet.cells.get_mut(&(row, col)) {
                cell.formula = parsed;
            }
        }
    }

    fn conditional(&mut self, cf: &Element, sheet: &mut Sheet) {
        let areas: Vec<Area> = cf
            .attr("sqref")
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(Area::parse)
            .collect();
        let mut rules = Vec::new();
        for rule in cf.elements().filter(|e| e.name == "cfRule") {
            let formulas: Vec<String> = rule
                .elements()
                .filter(|e| e.name == "formula")
                .map(Element::text)
                .collect();
            let kind = match rule.attr("type") {
                Some("cellIs") => RuleKind::CellIs {
                    operator: rule.attr("operator").unwrap_or("equal").to_string(),
                    formulas,
                },
                Some("expression") if !formulas.is_empty() => {
                    RuleKind::Expression(formulas[0].clone())
                }
                _ => {
                    self.unsupported(sheet.visible, "conditional-formats");
                    continue;
                }
            };
            rules.push(Rule {
                kind,
                dxf: rule.attr("dxfId").and_then(|v| v.parse().ok()),
                priority: rule
                    .attr("priority")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
                stop: rule.attr("stopIfTrue").is_some_and(truthy),
            });
        }
        if !rules.is_empty() && !areas.is_empty() {
            sheet.conditionals.push(Conditional { areas, rules });
        }
    }

    fn page(&mut self, root: &Element) -> Page {
        let mut page = Page::default();
        if let Some(m) = root.child("pageMargins") {
            let inch = |name: &str, default: f64| {
                m.attr(name)
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| *v >= 0.0)
                    .map_or(default, |v| v * 72.0)
            };
            page.left = inch("left", page.left);
            page.right = inch("right", page.right);
            page.top = inch("top", page.top);
            page.bottom = inch("bottom", page.bottom);
            page.header = inch("header", page.header);
            page.footer = inch("footer", page.footer);
        }
        let fit_to_page = root
            .child("sheetPr")
            .and_then(|p| p.child("pageSetUpPr"))
            .and_then(|p| p.attr("fitToPage"))
            .is_some_and(truthy);
        if let Some(setup) = root.child("pageSetup") {
            let (w, h) = paper(
                setup
                    .attr("paperSize")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1),
            );
            let (w, h) = match (
                setup.attr("paperWidth").and_then(length),
                setup.attr("paperHeight").and_then(length),
            ) {
                (Some(w), Some(h)) => (w, h),
                _ => (w, h),
            };
            let landscape = setup.attr("orientation") == Some("landscape");
            (page.width, page.height) = if landscape { (h, w) } else { (w, h) };
            page.scale = setup
                .attr("scale")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|s| (10.0..=400.0).contains(s))
                .unwrap_or(100.0);
            if fit_to_page {
                let n = |name: &str| setup.attr(name).and_then(|v| v.parse().ok()).unwrap_or(1);
                page.fit = Some((n("fitToWidth"), n("fitToHeight")));
            }
            if setup.attr("useFirstPageNumber").is_some_and(truthy) {
                page.first_page_number = setup.attr("firstPageNumber").and_then(|v| v.parse().ok());
            }
            page.over_then_down = setup.attr("pageOrder") == Some("overThenDown");
        } else if fit_to_page {
            page.fit = Some((1, 1));
        }
        if let Some(options) = root.child("printOptions") {
            page.center_horizontally = options.attr("horizontalCentered").is_some_and(truthy);
            page.center_vertically = options.attr("verticalCentered").is_some_and(truthy);
            page.grid_lines = options.attr("gridLines").is_some_and(truthy);
        }
        page
    }
}

enum Pending {
    Plain(String),
    Master(String, String),
    Follower(String),
    Unsupported,
}

fn truthy(value: &str) -> bool {
    value == "1" || value == "true"
}

fn error(text: &str) -> &'static str {
    const ERRORS: [&str; 7] = [
        "#DIV/0!", "#N/A", "#NAME?", "#NULL!", "#NUM!", "#REF!", "#VALUE!",
    ];
    ERRORS
        .iter()
        .find(|e| e.eq_ignore_ascii_case(text.trim()))
        .copied()
        .unwrap_or("#N/A")
}

/// `210mm`, `8.5in` → points.
fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let (number, unit) = text.split_at(text.find(|c: char| c.is_alphabetic())?);
    let n: f64 = number.parse().ok()?;
    match unit {
        "mm" => Some(n * 72.0 / 25.4),
        "cm" => Some(n * 72.0 / 2.54),
        "in" => Some(n * 72.0),
        _ => None,
    }
}

/// Paper sizes by `paperSize` code, portrait, in points.
fn paper(code: u32) -> (f64, f64) {
    let mm = |w: f64, h: f64| (w * 72.0 / 25.4, h * 72.0 / 25.4);
    match code {
        5 => (612.0, 1008.0),       // Legal
        7 => (522.0, 756.0),        // Executive
        8 => mm(297.0, 420.0),      // A3
        9 | 10 => mm(210.0, 297.0), // A4
        11 => mm(148.0, 210.0),     // A5
        12 => mm(250.0, 353.0),     // B4 (JIS)
        13 => mm(182.0, 257.0),     // B5 (JIS)
        3 => (792.0, 1224.0),       // Tabloid
        _ => (612.0, 792.0),        // Letter
    }
}
