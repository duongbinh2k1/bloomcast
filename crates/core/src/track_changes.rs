//! W105: tracked changes left in a template. Rendering copies them into
//! every generated document, where they show as revisions to accept or
//! reject (and deleted text may still hold old tags); the author should
//! accept or reject them in Word before saving the template.

use std::collections::BTreeMap;

use bloomcast_ooxml::{Package, TargetMode};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::normalize::template_parts;
use crate::{CoreError, Diagnostic, Location};

/// Revision elements, by what the author would call them.
fn kind(local_name: &str) -> Option<&'static str> {
    Some(match local_name {
        "ins" | "moveTo" | "cellIns" => "insertion",
        "del" | "moveFrom" | "cellDel" => "deletion",
        "rPrChange" | "pPrChange" | "sectPrChange" | "tblPrChange" | "trPrChange"
        | "tcPrChange" | "tblGridChange" | "numberingChange" | "cellMerge" => "formatting change",
        _ => return None,
    })
}

/// One W105 per part that holds tracked changes.
pub(crate) fn warnings(package: &Package) -> Result<Vec<Diagnostic>, CoreError> {
    let mut parts = template_parts(package)?;
    let main = package.main_document()?;
    for rel in package.relationships_of(&main)? {
        let kind = rel.rel_type.rsplit('/').next().unwrap_or_default();
        if rel.mode == TargetMode::Internal
            && matches!(kind, "footnotes" | "endnotes")
            && package.part(&rel.target).is_some()
            && !parts.contains(&rel.target)
        {
            parts.push(rel.target);
        }
    }
    let mut diagnostics = Vec::new();
    for part in parts {
        let Some(xml) = package.part(&part) else {
            continue;
        };
        if let Some(diagnostic) = scan(&part, xml)? {
            diagnostics.push(diagnostic);
        }
    }
    Ok(diagnostics)
}

fn scan(part: &str, xml: &[u8]) -> Result<Option<Diagnostic>, CoreError> {
    let mut reader = Reader::from_reader(xml);
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut paragraph = 0;
    let mut first = 0;
    loop {
        let element = match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => element,
            Ok(Event::Eof) => break,
            Ok(_) => continue,
            Err(error) => return Err(CoreError::xml(part, error)),
        };
        let name = element.local_name().into_inner().to_string();
        let name = name.as_str();
        if name == "p" {
            paragraph += 1;
        } else if let Some(kind) = kind(name) {
            *counts.entry(kind).or_default() += 1;
            if first == 0 {
                first = paragraph.max(1);
            }
        }
    }
    if counts.is_empty() {
        return Ok(None);
    }
    let found: Vec<String> = counts
        .iter()
        .map(|(kind, n)| {
            if *n == 1 {
                format!("1 {kind}")
            } else {
                format!("{n} {kind}s")
            }
        })
        .collect();
    let message = format!(
        "the template has tracked changes ({}); they stay in every document generated: accept or reject them in Word (Review → Accept/Reject all) before saving the template",
        found.join(", ")
    );
    Ok(Some(Diagnostic {
        code: "W105",
        message,
        location: Location {
            part: part.to_string(),
            paragraph: first,
            table: None,
            snippet: String::new(),
        },
    }))
}
