//! Relationship parts (`_rels/*.rels`).

use crate::{PackageError, part_name, xml};

/// Whether a relationship target is a part inside the package or an external URI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetMode {
    Internal,
    External,
}

/// One relationship. For internal targets, `target` is the resolved part name
/// (relative to the package root, no leading slash); external targets are kept verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    pub rel_type: String,
    pub target: String,
    pub mode: TargetMode,
}

/// Name of the relationships part of `source_part` (`""` = package root).
pub(crate) fn rels_part_for(source_part: &str) -> String {
    let source = source_part.trim_start_matches('/');
    match source.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None if source.is_empty() => "_rels/.rels".to_string(),
        None => format!("_rels/{source}.rels"),
    }
}

/// Source part of a relationships part (`""` for `_rels/.rels`), or `None`
/// if `rels_part` is not a relationships part name.
pub(crate) fn source_of(rels_part: &str) -> Option<String> {
    let (dir, file) = rels_part.rsplit_once('/')?;
    let source_file = file.strip_suffix(".rels")?;
    let parent = dir.strip_suffix("_rels")?;
    Some(format!("{parent}{source_file}"))
}

pub(crate) fn parse(
    source_part: &str,
    rels_part: &str,
    xml_bytes: &[u8],
) -> Result<Vec<Relationship>, PackageError> {
    let missing = |attr: &str| PackageError::InvalidXml {
        part: rels_part.to_string(),
        message: format!("Relationship without {attr}"),
    };
    let mut out = Vec::new();
    for element in xml::elements(rels_part, xml_bytes)? {
        if element.name != "Relationship" {
            continue;
        }
        let id = element.attr("Id").ok_or_else(|| missing("Id"))?;
        let rel_type = element.attr("Type").ok_or_else(|| missing("Type"))?;
        let raw_target = element.attr("Target").ok_or_else(|| missing("Target"))?;
        let external = element.attr("TargetMode") == Some("External");
        let (target, mode) = if external {
            (raw_target.to_string(), TargetMode::External)
        } else {
            (
                part_name::resolve(source_part, raw_target)?,
                TargetMode::Internal,
            )
        };
        out.push(Relationship {
            id: id.to_string(),
            rel_type: rel_type.to_string(),
            target,
            mode,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::rels_part_for;

    #[test]
    fn rels_part_names() {
        assert_eq!(rels_part_for(""), "_rels/.rels");
        assert_eq!(
            rels_part_for("word/document.xml"),
            "word/_rels/document.xml.rels"
        );
        assert_eq!(
            rels_part_for("/word/header1.xml"),
            "word/_rels/header1.xml.rels"
        );
    }
}
