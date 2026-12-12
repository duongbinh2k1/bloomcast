//! Small XML helpers: DOCTYPE guard (XXE, billion laughs) and flat element scanning.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::PackageError;

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Scans the prolog of an XML part up to its root element.
/// A DOCTYPE can only appear before the root element, so the rest is not read.
pub(crate) fn ensure_no_doctype(part: &str, xml: &[u8]) -> Result<(), PackageError> {
    let xml = xml.strip_prefix(UTF8_BOM).unwrap_or(xml);
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event() {
            Ok(Event::DocType(_)) => return Err(PackageError::DoctypeNotAllowed(part.to_string())),
            Ok(Event::Start(_) | Event::Empty(_) | Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(err) => {
                return Err(PackageError::InvalidXml {
                    part: part.to_string(),
                    message: err.to_string(),
                });
            }
        }
    }
}

/// Whether a part name denotes an XML part that must be checked.
pub(crate) fn is_xml_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".xml") || lower.ends_with(".rels")
}

/// An element with its local name and attributes (local names, decoded values).
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Collects every start/empty element of a small XML part (content types,
/// relationships). Not meant for large parts such as `document.xml`.
pub(crate) fn elements(part: &str, xml: &[u8]) -> Result<Vec<Element>, PackageError> {
    let invalid = |message: String| PackageError::InvalidXml {
        part: part.to_string(),
        message,
    };
    let xml = xml.strip_prefix(UTF8_BOM).unwrap_or(xml);
    let mut reader = Reader::from_reader(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event().map_err(|e| invalid(e.to_string()))? {
            Event::DocType(_) => return Err(PackageError::DoctypeNotAllowed(part.to_string())),
            Event::Start(e) | Event::Empty(e) => out.push(element_of(&e).map_err(invalid)?),
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// Removes the elements for which `remove` returns true (with their content) from
/// a small XML part. Returns `None` when nothing matched, so the part stays as is.
pub(crate) fn remove_elements(
    part: &str,
    xml: &[u8],
    remove: impl Fn(&Element) -> bool,
) -> Result<Option<Vec<u8>>, PackageError> {
    let invalid = |message: String| PackageError::InvalidXml {
        part: part.to_string(),
        message,
    };
    let bom = if xml.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    let mut reader = Reader::from_reader(&xml[bom..]);
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    // Start offset and depth of an element being removed.
    let mut removing: Option<(usize, usize)> = None;
    let mut depth = 0usize;
    loop {
        let before = bom + usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX - bom);
        let event = reader.read_event().map_err(|e| invalid(e.to_string()))?;
        let after = bom + usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX - bom);
        match event {
            Event::DocType(_) => return Err(PackageError::DoctypeNotAllowed(part.to_string())),
            Event::Start(e) => {
                if removing.is_none() && remove(&element_of(&e).map_err(invalid)?) {
                    removing = Some((before, depth));
                }
                depth += 1;
            }
            Event::Empty(e) => {
                if removing.is_none() && remove(&element_of(&e).map_err(invalid)?) {
                    cuts.push((before, after));
                }
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if let Some((start, at)) = removing
                    && at == depth
                {
                    cuts.push((start, after));
                    removing = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if cuts.is_empty() {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(xml.len());
    let mut cursor = 0;
    for (start, end) in cuts {
        out.extend_from_slice(&xml[cursor..start]);
        cursor = end;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok(Some(out))
}

fn element_of(e: &quick_xml::events::BytesStart) -> Result<Element, String> {
    let mut attributes = Vec::new();
    for attr in e.attributes() {
        let attr = attr.map_err(|e| e.to_string())?;
        let key = attr.key.local_name().into_inner().to_string();
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|e| e.to_string())?
            .into_owned();
        attributes.push((key, value));
    }
    Ok(Element {
        name: e.local_name().into_inner().to_string(),
        attributes,
    })
}

/// Escapes a value for a double-quoted attribute.
pub(crate) fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// Inserts `element` as the last child of the root element (turning a
/// self-closing root into an open one).
pub(crate) fn append_to_root(
    part: &str,
    xml: &[u8],
    element: &str,
) -> Result<Vec<u8>, PackageError> {
    let invalid = |message: String| PackageError::InvalidXml {
        part: part.to_string(),
        message,
    };
    let bom = if xml.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    let mut reader = Reader::from_reader(&xml[bom..]);
    let mut depth = 0usize;
    loop {
        let before = bom + usize::try_from(reader.buffer_position()).unwrap_or(0);
        let event = reader.read_event().map_err(|e| invalid(e.to_string()))?;
        let after = bom + usize::try_from(reader.buffer_position()).unwrap_or(0);
        match event {
            Event::DocType(_) => return Err(PackageError::DoctypeNotAllowed(part.to_string())),
            Event::Start(_) => depth += 1,
            Event::Empty(e) if depth == 0 => {
                // `<Root …/>` → `<Root …>element</Root>`
                let name = e.name().into_inner().to_string();
                let open = &xml[before..after - 2];
                let open = open.strip_suffix(b" ").unwrap_or(open);
                return Ok([
                    &xml[..before],
                    open,
                    b">",
                    element.as_bytes(),
                    format!("</{name}>").as_bytes(),
                    &xml[after..],
                ]
                .concat());
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok([&xml[..before], element.as_bytes(), &xml[before..]].concat());
                }
            }
            Event::Eof => return Err(invalid("no root element".to_string())),
            _ => {}
        }
    }
}
