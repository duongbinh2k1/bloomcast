//! XML around the rows of a rendered sheet (dimension, merged cells,
//! conditional formats, validations, links, page breaks) and the workbook
//! parts that point into sheets (defined names, tables, the calculation chain).

use bloomcast_ooxml::{Package, TargetMode};
use quick_xml::Reader;
use quick_xml::escape::unescape;
use quick_xml::events::Event;

use super::read::{Attributes, attributes, get, write_attributes};
use super::refs::RowMap;
use crate::CoreError;

/// What to do with an element.
enum Change {
    Keep,
    /// The start tag with these attributes.
    Attributes(Attributes),
    /// The whole element replaced by this XML (empty: removed).
    Replace(String),
}

fn set(attrs: &mut Attributes, name: &str, value: String) {
    match attrs.iter_mut().find(|(k, _)| k == name) {
        Some(entry) => entry.1 = value,
        None => attrs.push((name.to_string(), value)),
    }
}

/// Rewrites elements chosen by `f(local name, parent's local name, attributes)`.
fn rewrite(xml: &[u8], mut f: impl FnMut(&str, &str, &Attributes) -> Change) -> Vec<u8> {
    let mut reader = Reader::from_reader(xml);
    // A sheet's head and tail are pieces: unclosed or unopened elements.
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    let mut out = Vec::with_capacity(xml.len());
    let mut copied = 0;
    let mut names: Vec<String> = Vec::new();
    // Depth at which a replaced element's content is being skipped.
    let mut skipping: Option<usize> = None;
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let Ok(event) = reader.read_event() else {
            return xml.to_vec(); // already read once; keep it as it is
        };
        let after = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let empty = xml.get(after.saturating_sub(2)..after) == Some(b"/>");
                let local = e.local_name().as_ref().to_string();
                if skipping.is_none() {
                    let parent = names.last().map_or("", String::as_str);
                    let attrs = attributes(&e);
                    match f(&local, parent, &attrs) {
                        Change::Keep => {}
                        Change::Attributes(attrs) => {
                            out.extend_from_slice(&xml[copied..before]);
                            out.push(b'<');
                            out.extend_from_slice(e.name().as_ref().as_bytes());
                            out.extend(write_attributes(&attrs, &[]));
                            out.extend_from_slice(if empty { b"/>" } else { b">" });
                            copied = after;
                        }
                        Change::Replace(text) => {
                            out.extend_from_slice(&xml[copied..before]);
                            out.extend_from_slice(text.as_bytes());
                            copied = after;
                            if !empty {
                                skipping = Some(names.len());
                            }
                        }
                    }
                }
                if !empty {
                    names.push(local);
                }
            }
            Event::End(_) => {
                names.pop();
                if skipping == Some(names.len()) {
                    skipping = None;
                    copied = after;
                } else if skipping.is_some() {
                    copied = after;
                }
            }
            Event::Eof => break,
            _ => {
                if skipping.is_some() {
                    copied = after;
                }
            }
        }
    }
    out.extend_from_slice(&xml[copied..]);
    out
}

/// Moves the references in a sheet's XML outside `<sheetData>`.
pub(crate) fn fix_sheet_xml(xml: &[u8], map: &RowMap) -> Vec<u8> {
    let mut merges = None;
    let moved = rewrite(xml, |name, parent, attrs| {
        let mut attrs = attrs.clone();
        let sqref = |attrs: &mut Attributes, key: &str, spread: bool| -> Option<bool> {
            let value = get(attrs, key)?.to_string();
            match map.move_sqref(&value, spread) {
                Some(moved) => {
                    set(attrs, key, moved);
                    Some(true)
                }
                None => Some(false),
            }
        };
        match name {
            "dimension" => {
                let Some(value) = get(&attrs, "ref") else {
                    return Change::Keep;
                };
                let last = map.last_out().max(1);
                let (first, end) = value.split_once(':').unwrap_or((value, value));
                let column_of = |cell: &str| {
                    cell.trim_end_matches(|c: char| c.is_ascii_digit())
                        .to_string()
                };
                let moved = format!("{first}:{}{last}", column_of(end));
                set(&mut attrs, "ref", moved);
                Change::Attributes(attrs)
            }
            "selection" | "pane" => {
                for key in ["activeCell", "sqref", "topLeftCell"] {
                    if let Some(value) = get(&attrs, key).map(str::to_string)
                        && let Some(moved) = map.move_sqref(&value, false)
                    {
                        set(&mut attrs, key, moved);
                    }
                }
                Change::Attributes(attrs)
            }
            "mergeCell" => {
                let Some(value) = get(&attrs, "ref") else {
                    return Change::Keep;
                };
                let ranges = map.move_merge(value);
                *merges.get_or_insert(0) += ranges.len();
                Change::Replace(
                    ranges
                        .iter()
                        .map(|r| format!("<mergeCell ref=\"{r}\"/>"))
                        .collect(),
                )
            }
            "conditionalFormatting"
            | "dataValidation"
            | "ignoredError"
            | "protectedRange"
            | "autoFilter" => {
                match sqref(
                    &mut attrs,
                    if name == "autoFilter" { "ref" } else { "sqref" },
                    true,
                ) {
                    Some(true) => Change::Attributes(attrs),
                    Some(false) => Change::Replace(String::new()),
                    None => Change::Keep,
                }
            }
            "hyperlink" => match sqref(&mut attrs, "ref", false) {
                Some(true) => Change::Attributes(attrs),
                Some(false) => Change::Replace(String::new()),
                None => Change::Keep,
            },
            "brk" if parent == "rowBreaks" => {
                let row = get(&attrs, "id").and_then(|id| id.parse().ok());
                match row.and_then(|r| map.single(r, &[])) {
                    Some(out) => {
                        set(&mut attrs, "id", out.to_string());
                        Change::Attributes(attrs)
                    }
                    None => Change::Replace(String::new()),
                }
            }
            _ => Change::Keep,
        }
    });
    let Some(count) = merges else { return moved };
    // Merged cells: the count follows, and an empty list is removed.
    rewrite(&moved, |name, _, attrs| match name {
        "mergeCells" if count == 0 => Change::Replace(String::new()),
        "mergeCells" => {
            let mut attrs = attrs.clone();
            if get(&attrs, "count").is_some() {
                set(&mut attrs, "count", count.to_string());
            }
            Change::Attributes(attrs)
        }
        _ => Change::Keep,
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Workbook parts after the sheets are rendered: defined names (print
/// areas…) and tables follow the rows, the calculation chain is dropped
/// and Excel recalculates formulas on opening.
pub(crate) fn finish(
    package: &mut Package,
    workbook: &str,
    rendered: &[(String, String, RowMap)],
    strings: &[usize],
) -> Result<(), CoreError> {
    let rels = package.relationships_of(workbook)?;
    if let Some(shared) = rels
        .iter()
        .find(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with("/sharedStrings"))
        && !strings.is_empty()
        && let Some(xml) = package.part(&shared.target).map(<[u8]>::to_vec)
    {
        let mut index = 0;
        let emptied = rewrite(&xml, |name, _, _| {
            if name != "si" {
                return Change::Keep;
            }
            index += 1;
            if strings.binary_search(&(index - 1)).is_ok() {
                Change::Replace("<si><t></t></si>".to_string())
            } else {
                Change::Keep
            }
        });
        package.set_part(&shared.target, emptied)?;
    }
    if let Some(chain) = rels
        .iter()
        .find(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with("/calcChain"))
    {
        package.delete_part(&chain.target)?;
    }
    if let Some(xml) = package.part(workbook).map(<[u8]>::to_vec) {
        package.set_part(workbook, fix_workbook(&xml, rendered))?;
    }
    for (_, part, map) in rendered {
        for rel in package.relationships_of(part)? {
            if rel.mode != TargetMode::Internal || !rel.rel_type.ends_with("/table") {
                continue;
            }
            let Some(xml) = package.part(&rel.target).map(<[u8]>::to_vec) else {
                continue;
            };
            let fixed = rewrite(&xml, |name, _, attrs| {
                if !matches!(name, "table" | "autoFilter" | "sortState") {
                    return Change::Keep;
                }
                let mut attrs = attrs.clone();
                if let Some(moved) = get(&attrs, "ref").and_then(|r| map.move_sqref(r, true)) {
                    set(&mut attrs, "ref", moved);
                }
                Change::Attributes(attrs)
            });
            package.set_part(&rel.target, fixed)?;
        }
    }
    Ok(())
}

fn fix_workbook(xml: &[u8], rendered: &[(String, String, RowMap)]) -> Vec<u8> {
    let mut has_calc = false;
    let mut out = rewrite(xml, |name, _, attrs| {
        if name != "calcPr" {
            return Change::Keep;
        }
        has_calc = true;
        let mut attrs = attrs.clone();
        set(&mut attrs, "fullCalcOnLoad", "1".to_string());
        Change::Attributes(attrs)
    });
    if !has_calc {
        let text = String::from_utf8_lossy(&out).into_owned();
        let at = ["</definedNames>", "<definedNames/>", "</sheets>"]
            .iter()
            .find_map(|anchor| text.find(anchor).map(|i| i + anchor.len()));
        if let Some(at) = at {
            out = format!(
                "{}<calcPr fullCalcOnLoad=\"1\"/>{}",
                &text[..at],
                &text[at..]
            )
            .into_bytes();
        }
    }
    // Defined names: their text is a formula with sheet-qualified references.
    let mut reader = Reader::from_reader(out.as_slice());
    let mut result = Vec::with_capacity(out.len());
    let mut copied = 0;
    let mut start = None;
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let Ok(event) = reader.read_event() else {
            return out.clone();
        };
        let after = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match event {
            Event::Start(e) if e.local_name().as_ref() == "definedName" => start = Some(after),
            Event::End(e) if e.local_name().as_ref() == "definedName" => {
                let Some(from) = start.take() else { continue };
                let raw = String::from_utf8_lossy(&out[from..before]).into_owned();
                let Ok(text) = unescape(&raw) else { continue };
                let mut moved = text.into_owned();
                for (name, _, map) in rendered {
                    moved = map.move_formula(&moved, name, false, &[]);
                }
                result.extend_from_slice(&out[copied..from]);
                result.extend_from_slice(escape(&moved).as_bytes());
                copied = before;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    result.extend_from_slice(&out[copied..]);
    result
}
