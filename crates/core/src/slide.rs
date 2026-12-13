//! Presentation templates (PPTX): slides repeated or removed by a block
//! with `scope="slide"`, and the package edits that add or remove slides.
//!
//! Text on slides goes through the same normalization and IR as Word text
//! (DrawingML `a:p`/`a:r`/`a:t` have the same shape). A block with
//! `scope="slide"` covers the whole slide wherever its tags are: at compile
//! its two tags are taken out (with their paragraph, or their shape, when
//! they were its only text) and the slide's IR is wrapped in the block.

use std::ops::Range;

use bloomcast_ooxml::{Package, TargetMode};

use crate::ir::tree::{self, Tree};
use crate::ir::{Branch, Node, Scope};
use crate::normalize::NormalizedPart;
use crate::syntax::Expr;
use crate::syntax::{BlockKind, ParsedPart, ParsedTag, Tag};
use crate::{CoreError, Diagnostic};

const SLIDE_REL: &str = "/slide";
const NOTES_REL: &str = "/notesSlide";
const SLIDE_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

/// Whether a part is a slide (not a layout, master or notes page).
pub(crate) fn is_slide(part: &str) -> bool {
    part.starts_with("ppt/slides/")
}

/// The slides of a presentation in order, each followed by its notes page.
pub(crate) fn story_parts(package: &Package, presentation: &str) -> Result<Vec<String>, CoreError> {
    let mut parts = Vec::new();
    for slide in slides(package, presentation)? {
        let notes = package
            .relationships_of(&slide)?
            .into_iter()
            .find(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with(NOTES_REL))
            .map(|r| r.target)
            .filter(|n| package.part(n).is_some());
        parts.push(slide);
        parts.extend(notes);
    }
    Ok(parts)
}

/// Slide parts in the order of `p:sldIdLst`.
fn slides(package: &Package, presentation: &str) -> Result<Vec<String>, CoreError> {
    let rels = package.relationships_of(presentation)?;
    let xml = package.part(presentation).unwrap_or_default();
    let mut slides = Vec::new();
    for id in slide_ids(xml).into_iter().map(|s| s.rel) {
        if let Some(rel) = rels
            .iter()
            .find(|r| r.id == id && r.rel_type.ends_with(SLIDE_REL))
            && package.part(&rel.target).is_some()
            && !slides.contains(&rel.target)
        {
            slides.push(rel.target.clone());
        }
    }
    Ok(slides)
}

/// One `<p:sldId id="…" r:id="…"/>` of `presentation.xml`.
struct SlideId {
    range: Range<usize>,
    id: u64,
    rel: String,
}

fn slide_ids(xml: &[u8]) -> Vec<SlideId> {
    let text = String::from_utf8_lossy(xml);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("sldId ").map(|i| from + i) {
        from = at + 1;
        let Some(start) = text[..at].rfind('<') else {
            continue;
        };
        let name = &text[start + 1..at];
        if !(name.is_empty() || name.ends_with(':')) {
            continue;
        }
        let Some(end) = text[at..].find('>').map(|i| at + i + 1) else {
            break;
        };
        let element = &text[start..end];
        let attribute = |key: &str| {
            let pattern = format!(" {key}=\"");
            let value = element.find(&pattern)? + pattern.len();
            Some(element[value..value + element[value..].find('"')?].to_string())
        };
        if let (Some(id), Some(rel)) = (attribute("id"), attribute("r:id")) {
            found.push(SlideId {
                range: start..end,
                id: id.parse().unwrap_or(0),
                rel,
            });
        }
    }
    found
}

/// The block opening a repeated or conditional slide.
pub(crate) struct SlideBlock {
    pub tag: Tag,
}

impl SlideBlock {
    /// The slide's IR inside the block.
    pub(crate) fn wrap(self, body: Vec<Node>) -> Node {
        let condition = |cond: Expr, body: Vec<Node>| Node::If {
            scope: Scope::Slide,
            branches: vec![Branch { cond, body }],
            otherwise: Vec::new(),
        };
        match self.tag {
            Tag::Each {
                list, item, index, ..
            } => Node::Each {
                list,
                item,
                index,
                scope: Scope::Slide,
                body,
                empty: Vec::new(),
                merge: None,
            },
            Tag::Unless { cond, .. } => condition(Expr::Not(Box::new(cond)), body),
            Tag::If { cond, .. } => condition(cond, body),
            // `take_block` only returns blocks.
            _ => condition(Expr::Literal(crate::syntax::Literal::Bool(true)), body),
        }
    }
}

/// The slide block of a compiled slide, if its IR is one.
pub(crate) fn block_of(nodes: &[Node]) -> Option<&Node> {
    match nodes {
        [
            node @ (Node::Each {
                scope: Scope::Slide,
                ..
            }
            | Node::If {
                scope: Scope::Slide,
                ..
            }),
        ] => Some(node),
        _ => None,
    }
}

/// Tags that only make sense in Word: E001 on a slide or notes page.
pub(crate) fn unsupported(normalized: &NormalizedPart, parsed: &ParsedPart) -> Vec<Diagnostic> {
    parsed
        .tags
        .iter()
        .filter_map(|t| {
            let in_alt_text = normalized.xml.get(t.range.start) == Some(&b'<');
            let reason = match &t.tag {
                Tag::Image { .. } if !in_alt_text => {
                    "on a slide, an image tag goes in the alt text of a sample picture"
                }
                Tag::RichText(_) => "rich text is not supported in presentations yet",
                Tag::PageBreak => "a page break has no meaning in a presentation",
                _ => return None,
            };
            Some(Diagnostic {
                code: "E001",
                message: format!("Invalid tag {}: {reason}", t.text),
                location: t.location.clone(),
            })
        })
        .collect()
}

/// Finds a `scope="slide"` block in a normalized slide and returns it with
/// the slide's XML without its two tags. Errors name the tag.
pub(crate) fn take_block(
    normalized: &NormalizedPart,
    parsed: &ParsedPart,
) -> Result<Option<(SlideBlock, Vec<u8>)>, Vec<Diagnostic>> {
    let is_slide_scope = |t: &ParsedTag| {
        t.tag
            .options()
            .iter()
            .any(|o| o.name == "scope" && o.value == "slide")
    };
    let Some(open) = parsed.tags.iter().position(is_slide_scope) else {
        return Ok(None);
    };
    let part = &normalized.part;
    let error = |tag: &ParsedTag, message: String| {
        vec![Diagnostic {
            code: "E005",
            message,
            location: tag.location.clone(),
        }]
    };
    let opening = &parsed.tags[open];
    if !is_slide(part) {
        let message = format!(
            "{}: scope=\"slide\" is only allowed on a slide",
            opening.text
        );
        return Err(error(opening, message));
    }
    let kind = match opening.tag {
        Tag::Each { .. } => BlockKind::Each,
        Tag::If { .. } => BlockKind::If,
        Tag::Unless { .. } => BlockKind::Unless,
        _ => return Ok(None),
    };
    // The matching closing tag; nested blocks are counted.
    let mut depth = 0usize;
    let mut close = None;
    for (i, t) in parsed.tags.iter().enumerate().skip(open + 1) {
        match &t.tag {
            Tag::Each { .. } | Tag::If { .. } | Tag::Unless { .. } => depth += 1,
            Tag::Close(k) if depth == 0 && *k == kind => {
                close = Some(i);
                break;
            }
            Tag::Close(_) => depth = depth.saturating_sub(1),
            Tag::Else | Tag::ElseIf(_) if depth == 0 => {
                let message = format!("{} is not supported with scope=\"slide\"", t.text);
                return Err(error(t, message));
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        let message = format!("{} is not closed on this slide", opening.text);
        return Err(error(opening, message));
    };
    if let Some(other) = parsed
        .tags
        .iter()
        .skip(open + 1)
        .find(|t| is_slide_scope(t))
    {
        let message = format!(
            "{}: a slide can hold only one block with scope=\"slide\"",
            other.text
        );
        return Err(error(other, message));
    }
    let xml = &normalized.xml;
    let ranges = [
        parsed.tags[open].range.clone(),
        parsed.tags[close].range.clone(),
    ];
    let tree = tree::scan(part, xml)
        .map_err(|e| vec![crate::render::data_diagnostic(part, "E008", e.to_string())])?;
    let edits = removal(xml, &tree, &ranges);
    Ok(Some((
        SlideBlock {
            tag: opening.tag.clone(),
        },
        apply(xml, edits),
    )))
}

/// Edits taking the tags out: the tag text alone, its paragraph when that
/// held no other text, or its shape when none of the shape's text is left.
fn removal(xml: &[u8], tree: &Tree, tags: &[Range<usize>]) -> Vec<Range<usize>> {
    // Text left in an element once the tags are gone.
    let text_left = |element: usize| {
        let range = tree.elements[element].range();
        tree.texts
            .iter()
            .filter(|(_, content)| range.start <= content.start && content.end <= range.end)
            .any(|(_, content)| {
                let mut kept = Vec::new();
                let mut at = content.start;
                for tag in tags
                    .iter()
                    .filter(|t| content.start <= t.start && t.end <= content.end)
                {
                    kept.extend_from_slice(&xml[at..tag.start]);
                    at = tag.end;
                }
                kept.extend_from_slice(&xml[at..content.end]);
                kept.iter().any(|b| !b.is_ascii_whitespace())
            })
    };
    let mut edits: Vec<Range<usize>> = Vec::new();
    for tag in tags {
        let Some(text) = tree.containing(tag.start) else {
            edits.push(tag.clone());
            continue;
        };
        let paragraph = tree.nearest(text, "p");
        let shape = paragraph.and_then(|p| tree.nearest(p, "sp"));
        let edit = match (paragraph, shape) {
            (Some(_), Some(s)) if !text_left(s) && !has_picture_fill(xml, tree, s) => {
                tree.elements[s].range()
            }
            (Some(p), _) if !text_left(p) => tree.elements[p].range(),
            _ => tag.clone(),
        };
        edits.push(edit);
    }
    edits.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for edit in edits {
        match merged.last() {
            Some(last) if edit.start < last.end => {}
            _ => merged.push(edit),
        }
    }
    merged
}

/// A shape filled with a picture is kept even without text.
fn has_picture_fill(xml: &[u8], tree: &Tree, shape: usize) -> bool {
    xml[tree.elements[shape].range()]
        .windows(8)
        .any(|w| w == b"blipFill")
}

fn apply(xml: &[u8], removed: Vec<Range<usize>>) -> Vec<u8> {
    let mut out = Vec::with_capacity(xml.len());
    let mut at = 0;
    for range in removed {
        out.extend_from_slice(&xml[at..range.start]);
        at = range.end;
    }
    out.extend_from_slice(&xml[at..]);
    out
}

/// Replaces `slide` by its rendered copies (none removes it), in place in
/// the slide order. Copies get the slide's relationships except its notes.
pub(crate) fn place_copies(
    package: &mut Package,
    presentation: &str,
    slide: &str,
    copies: Vec<Vec<u8>>,
) -> Result<(), CoreError> {
    let rels = package.relationships_of(presentation)?;
    let Some(rel) = rels
        .iter()
        .find(|r| r.target == slide && r.rel_type.ends_with(SLIDE_REL))
        .cloned()
    else {
        return Ok(());
    };
    let xml = package.part(presentation).unwrap_or_default().to_vec();
    let ids = slide_ids(&xml);
    let Some(own) = ids.iter().find(|s| s.rel == rel.id) else {
        return Ok(());
    };
    let mut copies = copies.into_iter();
    let Some(first) = copies.next() else {
        // No copy: the slide and its notes go away.
        let edited = [&xml[..own.range.start], &xml[own.range.end..]].concat();
        package.set_part(presentation, edited)?;
        let notes: Vec<String> = package
            .relationships_of(slide)?
            .into_iter()
            .filter(|r| r.mode == TargetMode::Internal && r.rel_type.ends_with(NOTES_REL))
            .map(|r| r.target)
            .collect();
        package.delete_part(slide)?;
        for note in notes {
            package.delete_part(&note)?;
        }
        return Ok(());
    };
    package.set_part(slide, first)?;
    let slide_rels: Vec<_> = package
        .relationships_of(slide)?
        .into_iter()
        .filter(|r| !r.rel_type.ends_with(NOTES_REL))
        .collect();
    let first_id = ids.iter().map(|s| s.id).max().unwrap_or(255).max(255) + 1;
    let prefix = String::from_utf8_lossy(&xml[own.range.clone()])
        .trim_start_matches('<')
        .split_once("sldId")
        .map(|(p, _)| p.to_string())
        .unwrap_or_default();
    let mut inserted = String::new();
    for (id, copy) in (first_id..).zip(copies) {
        let name = free_slide_name(package, slide);
        package.set_part(&name, copy)?;
        package.ensure_override_content_type(&name, SLIDE_TYPE)?;
        copy_relationships(package, &name, &slide_rels)?;
        let rel_id = free_id(package, presentation, "rIdBloomcastSlide")?;
        let target = crate::image::relative(presentation, &name);
        package.add_relationship(presentation, &rel_id, &rel.rel_type, &target)?;
        inserted.push_str(&format!(r#"<{prefix}sldId id="{id}" r:id="{rel_id}"/>"#));
    }
    let edited = [
        &xml[..own.range.end],
        inserted.as_bytes(),
        &xml[own.range.end..],
    ]
    .concat();
    package.set_part(presentation, edited)?;
    Ok(())
}

/// An unused `slideN.xml` name next to `slide`.
fn free_slide_name(package: &Package, slide: &str) -> String {
    let folder = slide.rsplit_once('/').map_or("", |(dir, _)| dir);
    (1..)
        .map(|n| format!("{folder}/slide{n}.xml"))
        .find(|name| package.part(name).is_none())
        .unwrap_or_default()
}

/// An unused relationship id of `part`: `prefix` and a number.
fn free_id(package: &Package, part: &str, prefix: &str) -> Result<String, CoreError> {
    let used: Vec<String> = package
        .relationships_of(part)?
        .into_iter()
        .map(|r| r.id)
        .collect();
    Ok((1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|id| !used.contains(id))
        .unwrap_or_default())
}

/// Gives `copy` the relationships `rels` of the slide it was rendered from.
fn copy_relationships(
    package: &mut Package,
    copy: &str,
    rels: &[bloomcast_ooxml::Relationship],
) -> Result<(), CoreError> {
    for r in rels {
        match r.mode {
            TargetMode::Internal => {
                let target = crate::image::relative(copy, &r.target);
                package.add_relationship(copy, &r.id, &r.rel_type, &target)?;
            }
            TargetMode::External => {
                package.add_external_relationship(copy, &r.id, &r.rel_type, &r.target)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::slide_ids;

    #[test]
    fn reads_slide_ids_with_any_prefix() {
        let xml = br#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="300" r:id="rId7"/></p:sldIdLst><p:notesMasterIdLst/></p:presentation>"#;
        let ids = slide_ids(xml);
        assert_eq!(ids.len(), 2);
        assert_eq!((ids[1].id, ids[1].rel.as_str()), (300, "rId7"));
        assert_eq!(
            &xml[ids[0].range.clone()],
            br#"<p:sldId id="256" r:id="rId2"/>"#
        );
        assert!(slide_ids(br#"<sldIdLst><sldId id="5" r:id="a"/></sldIdLst>"#).len() == 1);
    }
}
