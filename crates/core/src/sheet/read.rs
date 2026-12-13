//! Reading a workbook's parts: sheet list, shared strings, and a
//! worksheet's rows and cells (with byte-exact attributes).

use std::collections::HashMap;

use bloomcast_ooxml::{Package, TargetMode};
use quick_xml::Reader;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};

use super::refs;
use crate::CoreError;

/// Attributes as written (values still XML-escaped), in order.
pub(crate) type Attributes = Vec<(String, String)>;

pub(crate) fn attributes(e: &BytesStart) -> Attributes {
    e.attributes()
        .with_checks(false)
        .flatten()
        .map(|a| (a.key.as_ref().to_string(), a.value.to_string()))
        .collect()
}

pub(crate) fn get<'a>(attrs: &'a Attributes, name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// ` key="value"` for each attribute but those in `skip`.
pub(crate) fn write_attributes(attrs: &Attributes, skip: &[&str]) -> Vec<u8> {
    let mut out = String::new();
    for (key, value) in attrs.iter().filter(|(k, _)| !skip.contains(&k.as_str())) {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(&value.replace('"', "&quot;"));
        out.push('"');
    }
    out.into_bytes()
}

fn position(reader: &Reader<&[u8]>) -> usize {
    usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
}

fn text_of(part: &str, raw: &[u8]) -> Result<String, CoreError> {
    let raw = String::from_utf8_lossy(raw);
    unescape(&raw)
        .map(|t| t.into_owned())
        .map_err(|e| CoreError::xml(part, e))
}

/// The worksheets of a workbook: (sheet name, part name), in tab order.
pub(crate) fn sheets(
    package: &Package,
    workbook: &str,
) -> Result<Vec<(String, String)>, CoreError> {
    let xml = package.part(workbook).unwrap_or_default();
    let targets: HashMap<String, String> = package
        .relationships_of(workbook)?
        .into_iter()
        .filter(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with("/worksheet"))
        .map(|r| (r.id, r.target))
        .collect();
    let mut reader = Reader::from_reader(xml);
    let mut sheets = Vec::new();
    loop {
        match reader
            .read_event()
            .map_err(|e| CoreError::xml(workbook, e))?
        {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "sheet" => {
                let attrs = attributes(&e);
                let name = get(&attrs, "name").map(|n| text_of(workbook, n.as_bytes()));
                let id = attrs
                    .iter()
                    .find(|(k, _)| k.ends_with(":id"))
                    .map(|(_, v)| v);
                if let (Some(name), Some(target)) = (name, id.and_then(|id| targets.get(id)))
                    && package.part(target).is_some()
                {
                    sheets.push((name?, target.clone()));
                }
            }
            Event::DocType(_) => return Err(CoreError::xml(workbook, "DOCTYPE is not allowed")),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(sheets)
}

/// The shared string table: the text of each `<si>` (runs joined, phonetic
/// guides left out).
pub(crate) fn shared_strings(package: &Package, workbook: &str) -> Result<Vec<String>, CoreError> {
    let Some(part) = package
        .relationships_of(workbook)?
        .into_iter()
        .find(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with("/sharedStrings"))
        .map(|r| r.target)
    else {
        return Ok(Vec::new());
    };
    let xml = package.part(&part).unwrap_or_default();
    let mut reader = Reader::from_reader(xml);
    let mut strings = Vec::new();
    let mut current: Option<String> = None;
    let mut phonetic = 0usize;
    let mut text_start = None;
    loop {
        let before = position(&reader);
        let event = reader.read_event().map_err(|e| CoreError::xml(&part, e))?;
        let after = position(&reader);
        match event {
            Event::Start(e) => match e.local_name().as_ref() {
                "si" => current = Some(String::new()),
                "rPh" => phonetic += 1,
                "t" if phonetic == 0 => text_start = Some(after),
                _ => {}
            },
            Event::Empty(e) if e.local_name().as_ref() == "si" => strings.push(String::new()),
            Event::End(e) => match e.local_name().as_ref() {
                "si" => strings.push(current.take().unwrap_or_default()),
                "rPh" => phonetic = phonetic.saturating_sub(1),
                "t" => {
                    if let (Some(start), Some(text)) = (text_start.take(), current.as_mut()) {
                        text.push_str(&text_of(&part, &xml[start..before])?);
                    }
                }
                _ => {}
            },
            Event::DocType(_) => return Err(CoreError::xml(&part, "DOCTYPE is not allowed")),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(strings)
}

#[derive(Debug, Clone)]
pub(crate) struct Formula {
    pub attrs: Attributes,
    pub text: String,
}

#[derive(Debug, Clone)]
pub(crate) struct SourceCell {
    pub column: u32,
    pub row: u32,
    /// Attributes but `r` (`t` included).
    pub attrs: Attributes,
    /// Content as written.
    pub inner: Vec<u8>,
    pub formula: Option<Formula>,
    /// The text of a shared or inline string cell.
    pub text: Option<String>,
    /// The shared string's index.
    pub shared: Option<usize>,
}

impl SourceCell {
    pub fn kind(&self) -> Option<&str> {
        get(&self.attrs, "t")
    }

    pub fn name(&self) -> String {
        format!("{}{}", refs::column_name(self.column), self.row)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SourceRow {
    pub number: u32,
    /// Attributes but `r`.
    pub attrs: Attributes,
    pub cells: Vec<SourceCell>,
}

/// A worksheet split around its rows.
#[derive(Debug, Clone)]
pub(crate) struct Worksheet {
    /// Everything up to and including `<sheetData>`.
    pub head: Vec<u8>,
    pub rows: Vec<SourceRow>,
    /// From `</sheetData>` to the end.
    pub tail: Vec<u8>,
}

#[derive(Default)]
struct CellState {
    cell: Option<SourceCell>,
    inner_start: usize,
    formula_start: Option<(Attributes, usize)>,
    value_start: Option<usize>,
    value: Option<String>,
    inline: Option<String>,
    inline_text_start: Option<usize>,
    phonetic: usize,
    /// Element depth inside the cell's `<c>`.
    depth: usize,
}

/// Reads a worksheet. `None` when it has no `<sheetData>` content.
pub(crate) fn worksheet(
    part: &str,
    xml: &[u8],
    strings: &[String],
) -> Result<Option<Worksheet>, CoreError> {
    // XML never holds NUL; rendering uses it to mark formulas.
    if xml.contains(&0) {
        return Err(CoreError::xml(part, "a NUL character is not allowed"));
    }
    let mut reader = Reader::from_reader(xml);
    let mut head_end = None;
    let mut rows: Vec<SourceRow> = Vec::new();
    let mut state = CellState::default();
    let mut next_row = 1;
    let mut next_column = 1;
    let mut tail_start = None;
    let mut depth = 0usize;
    loop {
        let before = position(&reader);
        let event = reader.read_event().map_err(|e| CoreError::xml(part, e))?;
        let after = position(&reader);
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        if tail_start.is_some() {
            // After the rows: only checked to be well-formed.
            match event {
                Event::DocType(_) => return Err(CoreError::xml(part, "DOCTYPE is not allowed")),
                Event::Eof if depth == 0 => {
                    let head = xml[..head_end.unwrap_or(0)].to_vec();
                    let tail = xml[tail_start.unwrap_or(0)..].to_vec();
                    return Ok(Some(Worksheet { head, rows, tail }));
                }
                Event::Eof => return Err(CoreError::xml(part, "an element is not closed")),
                _ => continue,
            }
        }
        let in_data = head_end.is_some();
        match event {
            Event::Start(e) if e.local_name().as_ref() == "sheetData" => head_end = Some(after),
            Event::Empty(e) if e.local_name().as_ref() == "sheetData" => return Ok(None),
            Event::End(e) if e.local_name().as_ref() == "sheetData" => {
                if state.cell.is_some() {
                    return Err(CoreError::xml(part, "a cell is not closed"));
                }
                tail_start = Some(before);
            }
            Event::Start(e) | Event::Empty(e)
                if in_data && state.cell.is_none() && e.local_name().as_ref() == "row" =>
            {
                let attrs = attributes(&e);
                let number = get(&attrs, "r")
                    .and_then(|r| r.parse().ok())
                    .unwrap_or(next_row);
                if rows.last().is_some_and(|r| r.number >= number) || number > refs::MAX_ROW {
                    return Err(CoreError::xml(
                        part,
                        format!("row {number} is out of order"),
                    ));
                }
                next_row = number + 1;
                next_column = 1;
                rows.push(SourceRow {
                    number,
                    attrs: attrs.into_iter().filter(|(k, _)| k != "r").collect(),
                    cells: Vec::new(),
                });
            }
            Event::Start(e) | Event::Empty(e)
                if in_data && state.cell.is_none() && e.local_name().as_ref() == "c" =>
            {
                let empty = xml.get(after.saturating_sub(2)..after) == Some(b"/>");
                let attrs = attributes(&e);
                let row = rows.last().map_or(next_row, |r| r.number);
                let column = get(&attrs, "r")
                    .and_then(refs::parse_cell)
                    .map_or(next_column, |(c, _)| c);
                next_column = column + 1;
                let cell = SourceCell {
                    column,
                    row,
                    attrs: attrs.into_iter().filter(|(k, _)| k != "r").collect(),
                    inner: Vec::new(),
                    formula: None,
                    text: None,
                    shared: None,
                };
                if empty {
                    push_cell(&mut rows, part, cell)?;
                } else {
                    state = CellState {
                        cell: Some(cell),
                        inner_start: after,
                        depth,
                        ..CellState::default()
                    };
                }
            }
            Event::Start(e) if state.cell.is_some() => match e.local_name().as_ref() {
                "f" => state.formula_start = Some((attributes(&e), after)),
                "v" => state.value_start = Some(after),
                "is" => state.inline = Some(String::new()),
                "rPh" => state.phonetic += 1,
                "t" if state.inline.is_some() && state.phonetic == 0 => {
                    state.inline_text_start = Some(after);
                }
                _ => {}
            },
            Event::Empty(e) if state.cell.is_some() && e.local_name().as_ref() == "f" => {
                if let Some(cell) = state.cell.as_mut() {
                    cell.formula = Some(Formula {
                        attrs: attributes(&e),
                        text: String::new(),
                    });
                }
            }
            Event::End(e) if state.cell.is_some() => match e.local_name().as_ref() {
                "f" => {
                    if let (Some((attrs, start)), Some(cell)) =
                        (state.formula_start.take(), state.cell.as_mut())
                    {
                        let text = text_of(part, &xml[start..before])?;
                        cell.formula = Some(Formula { attrs, text });
                    }
                }
                "v" => {
                    if let Some(start) = state.value_start.take() {
                        state.value = Some(text_of(part, &xml[start..before])?);
                    }
                }
                "rPh" => state.phonetic = state.phonetic.saturating_sub(1),
                "t" => {
                    if let (Some(start), Some(text)) =
                        (state.inline_text_start.take(), state.inline.as_mut())
                    {
                        text.push_str(&text_of(part, &xml[start..before])?);
                    }
                }
                "c" if depth + 1 == state.depth => {
                    let mut state = std::mem::take(&mut state);
                    let Some(mut cell) = state.cell.take() else {
                        continue;
                    };
                    cell.inner = xml[state.inner_start..before].to_vec();
                    if cell.kind() == Some("s") {
                        cell.shared = state.value.as_deref().and_then(|v| v.trim().parse().ok());
                    }
                    cell.text = match cell.kind() {
                        Some("s") => cell.shared.and_then(|i| strings.get(i).cloned()),
                        Some("inlineStr") => state.inline.take(),
                        _ => None,
                    };
                    push_cell(&mut rows, part, cell)?;
                }
                _ => {}
            },
            Event::DocType(_) => return Err(CoreError::xml(part, "DOCTYPE is not allowed")),
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

fn push_cell(rows: &mut [SourceRow], part: &str, cell: SourceCell) -> Result<(), CoreError> {
    let row = rows
        .last_mut()
        .ok_or_else(|| CoreError::xml(part, "a cell outside a row"))?;
    if row.cells.last().is_some_and(|c| c.column >= cell.column) {
        return Err(CoreError::xml(
            part,
            format!("cell {} is out of order", cell.name()),
        ));
    }
    row.cells.push(cell);
    Ok(())
}

/// Gives every member of a shared formula its own formula, so rows can be
/// copied and moved one by one.
pub(crate) fn unshare_formulas(sheet: &mut Worksheet) {
    let mut masters: HashMap<String, (u32, u32, String)> = HashMap::new();
    for row in &mut sheet.rows {
        for cell in &mut row.cells {
            let Some(formula) = cell.formula.as_mut() else {
                continue;
            };
            if get(&formula.attrs, "t") != Some("shared") {
                continue;
            }
            let Some(si) = get(&formula.attrs, "si").map(str::to_string) else {
                continue;
            };
            if !formula.text.is_empty() {
                masters.insert(si, (cell.row, cell.column, formula.text.clone()));
            } else if let Some((row, column, text)) = masters.get(&si) {
                let rows = i64::from(cell.row) - i64::from(*row);
                let columns = i64::from(cell.column) - i64::from(*column);
                formula.text = refs::shift(text, rows, columns);
            }
            formula
                .attrs
                .retain(|(k, _)| !matches!(k.as_str(), "t" | "si" | "ref"));
        }
    }
}
