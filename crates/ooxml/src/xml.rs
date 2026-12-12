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
            Event::Start(e) | Event::Empty(e) => {
                let mut attributes = Vec::new();
                for attr in e.attributes() {
                    let attr = attr.map_err(|e| invalid(e.to_string()))?;
                    let key = attr.key.local_name().into_inner().to_string();
                    let value = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|e| invalid(e.to_string()))?
                        .into_owned();
                    attributes.push((key, value));
                }
                let name = e.local_name().into_inner().to_string();
                out.push(Element { name, attributes });
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}
