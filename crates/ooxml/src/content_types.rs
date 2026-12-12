//! `[Content_Types].xml`: default content types by extension and overrides by part name.

use std::collections::HashMap;

use crate::{PackageError, part_name, xml};

pub(crate) const CONTENT_TYPES_PART: &str = "[Content_Types].xml";

/// Parsed `[Content_Types].xml`. Lookups are case-insensitive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentTypes {
    defaults: HashMap<String, String>,
    overrides: HashMap<String, String>,
}

impl ContentTypes {
    pub(crate) fn parse(xml_bytes: &[u8]) -> Result<Self, PackageError> {
        let mut types = Self::default();
        for element in xml::elements(CONTENT_TYPES_PART, xml_bytes)? {
            let content_type = element.attr("ContentType");
            match (element.name.as_str(), content_type) {
                ("Default", Some(ct)) => {
                    if let Some(ext) = element.attr("Extension") {
                        types.defaults.insert(ext.to_lowercase(), ct.to_string());
                    }
                }
                ("Override", Some(ct)) => {
                    if let Some(name) = element.attr("PartName") {
                        types.overrides.insert(part_name::key(name), ct.to_string());
                    }
                }
                _ => {}
            }
        }
        Ok(types)
    }

    /// Content type of a part: its override if any, else the default for its extension.
    pub fn of(&self, part: &str) -> Option<&str> {
        let key = part_name::key(part);
        if let Some(ct) = self.overrides.get(&key) {
            return Some(ct);
        }
        let file = key.rsplit('/').next().unwrap_or(&key);
        let (_, ext) = file.rsplit_once('.')?;
        self.defaults.get(ext).map(String::as_str)
    }
}
