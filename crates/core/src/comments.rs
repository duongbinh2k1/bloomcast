//! Comments (internal review notes) in a template: W104 at compile time, and
//! the `strip_comments` option that removes them from the output.

use bloomcast_ooxml::{Package, TargetMode};

use crate::CoreError;
use crate::ir::tree;

/// Relationship types (last URI segment) of the parts that hold comments.
const COMMENT_PART_TYPES: &[&str] = &[
    "comments",
    "commentsExtended",
    "commentsIds",
    "commentsExtensible",
];
/// Parts that can hold comment markers besides headers/footers.
const NOTE_PART_TYPES: &[&str] = &["footnotes", "endnotes"];
const MARKERS: &[&str] = &["commentRangeStart", "commentRangeEnd", "commentReference"];

fn related(package: &Package, types: &[&str]) -> Result<Vec<String>, CoreError> {
    let main = package.main_document()?;
    Ok(package
        .relationships_of(&main)?
        .into_iter()
        .filter(|r| r.mode == TargetMode::Internal && package.part(&r.target).is_some())
        .filter(|r| types.contains(&r.rel_type.rsplit('/').next().unwrap_or_default()))
        .map(|r| r.target)
        .collect())
}

/// Parts holding the comments themselves.
pub(crate) fn comment_parts(package: &Package) -> Result<Vec<String>, CoreError> {
    related(package, COMMENT_PART_TYPES)
}

/// Deletes the comment parts and every comment marker in `story_parts` and the
/// footnotes/endnotes.
pub(crate) fn strip(package: &mut Package, story_parts: &[String]) -> Result<(), CoreError> {
    let mut parts = story_parts.to_vec();
    parts.extend(related(package, NOTE_PART_TYPES)?);
    for part in parts {
        let Some(xml) = package.part(&part) else {
            continue;
        };
        if let Some(stripped) = strip_markers(&part, xml)? {
            package.set_part(&part, stripped)?;
        }
    }
    for part in comment_parts(package)? {
        package.delete_part(&part)?;
    }
    Ok(())
}

/// Removes `commentRangeStart/End`, and `commentReference` together with its run
/// when the run holds nothing else. `None` when the part has no markers.
fn strip_markers(part: &str, xml: &[u8]) -> Result<Option<Vec<u8>>, CoreError> {
    // Every marker name starts with "comment": skip reading parts without one.
    if !xml.windows(7).any(|w| w == b"comment") {
        return Ok(None);
    }
    let tree = tree::scan(part, xml)?;
    let mut cuts: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, element) in tree.elements.iter().enumerate() {
        if !MARKERS.contains(&element.name.as_str()) {
            continue;
        }
        let run = element.parent.filter(|&p| tree.name(p) == "r");
        let only_marker = run.is_some_and(|r| {
            tree.children[r]
                .iter()
                .all(|&c| c == index || tree.name(c) == "rPr")
        });
        cuts.push(match run {
            Some(r) if only_marker => tree.elements[r].range(),
            _ => element.range(),
        });
    }
    if cuts.is_empty() {
        return Ok(None);
    }
    cuts.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut out = Vec::with_capacity(xml.len());
    let mut cursor = 0;
    for cut in cuts {
        if cut.start < cursor {
            continue;
        }
        out.extend_from_slice(&xml[cursor..cut.start]);
        cursor = cut.end;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok(Some(out))
}
