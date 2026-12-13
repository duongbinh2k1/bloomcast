//! Sub-templates `{{> name}}` (`docs/04-template-syntax.md` §8): before the
//! main document is compiled, each paragraph holding only such a tag is
//! replaced by the body of the named template, which the host supplies
//! (core does no I/O). Its tags then compile as part of the main document,
//! in the data scope where the tag stands. Repeated until no sub-template
//! is left, at most [`MAX_DEPTH`] levels deep.

use std::collections::BTreeMap;
use std::sync::Arc;

use bloomcast_ooxml::{Limits, Package};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::ir::tree::{Tree, scan};
use crate::normalize::{Delimiters, normalize_part};
use crate::syntax::{ParsedTag, Tag, parse_part};
use crate::{CoreError, Diagnostic};

/// Supplies sub-templates by name: the .docx bytes, or `None` when there is
/// no such template. A closure `|name: &str| -> Option<Vec<u8>>` works.
pub trait PartialResolver: Send + Sync {
    fn resolve(&self, name: &str) -> Option<Vec<u8>>;
}

impl<F> PartialResolver for F
where
    F: Fn(&str) -> Option<Vec<u8>> + Send + Sync,
{
    fn resolve(&self, name: &str) -> Option<Vec<u8>> {
        self(name)
    }
}

impl std::fmt::Debug for dyn PartialResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PartialResolver")
    }
}

/// Sub-templates given up front, by name.
impl PartialResolver for BTreeMap<String, Vec<u8>> {
    fn resolve(&self, name: &str) -> Option<Vec<u8>> {
        self.get(name).cloned()
    }
}

/// The main document with its sub-templates inserted, and their names.
type Expanded = (Vec<u8>, Vec<String>);

/// Deepest nesting of sub-templates (one including itself stops here).
pub const MAX_DEPTH: usize = 8;

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WORDML: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// Elements whose paragraphs a sub-template may replace.
const BLOCK_PARENTS: &[&str] = &["body", "tc", "sdtContent"];

/// The main document with every sub-template inserted, and the names used
/// (each once, in first-use order). Problems are E012 errors; any other
/// template error is left for the normal pipeline to report.
pub(crate) fn expand(
    package: &Package,
    resolver: Option<&Arc<dyn PartialResolver>>,
    delimiters: &Delimiters,
    formatters: &[&str],
    limits: &Limits,
) -> Result<Option<Expanded>, CoreError> {
    let main = package.main_document()?;
    let Some(mut xml) = package.part(&main).map(<[u8]>::to_vec) else {
        return Ok(None);
    };
    let mut used: Vec<String> = Vec::new();
    let mut chain: Vec<Vec<String>> = Vec::new();
    for depth in 0..=MAX_DEPTH {
        let normalized = normalize_part(&main, &xml, delimiters)?;
        let parsed = parse_part(&normalized, delimiters, formatters);
        let has_errors = normalized
            .diagnostics
            .iter()
            .chain(&parsed.diagnostics)
            .any(Diagnostic::is_error);
        let partials: Vec<&ParsedTag> = parsed
            .tags
            .iter()
            .filter(|t| matches!(t.tag, Tag::Partial(_)))
            .collect();
        if partials.is_empty() || has_errors {
            return Ok((depth > 0).then_some((xml, used)));
        }
        if depth == MAX_DEPTH {
            let path: Vec<String> = chain.iter().map(|level| level.join(", ")).collect();
            return Err(error(
                partials[0],
                format!(
                    "sub-templates are nested more than {MAX_DEPTH} levels deep; does one include itself? ({})",
                    path.join(" → ")
                ),
            ));
        }
        let tree = scan(&main, &normalized.xml)?;
        let mut edits: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
        let mut namespaces: Vec<(String, String)> = Vec::new();
        let mut errors: Vec<Diagnostic> = Vec::new();
        let mut level = Vec::new();
        for tag in &partials {
            let Tag::Partial(name) = &tag.tag else {
                continue;
            };
            let paragraph = match lone_paragraph(&tree, &normalized.xml, &parsed.tags, tag) {
                Ok(p) => p,
                Err(message) => {
                    errors.push(diagnostic(tag, message));
                    continue;
                }
            };
            let Some(resolver) = resolver else {
                errors.push(diagnostic(
                    tag,
                    format!("{}: no sub-templates were given to the engine", tag.text),
                ));
                continue;
            };
            let Some(bytes) = resolver.resolve(name) else {
                errors.push(diagnostic(
                    tag,
                    format!("{}: no sub-template named \"{name}\"", tag.text),
                ));
                continue;
            };
            match body_of(name, &bytes, limits) {
                Ok(body) => {
                    namespaces.extend(body.namespaces);
                    edits.push((tree.elements[paragraph].range(), body.xml));
                    if !used.contains(name) {
                        used.push(name.clone());
                    }
                    level.push(name.clone());
                }
                Err(message) => errors.push(diagnostic(tag, format!("{}: {message}", tag.text))),
            }
        }
        if !errors.is_empty() {
            return Err(CoreError::Template(errors));
        }
        chain.push(level);
        let mut next = normalized.xml.clone();
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, body) in edits {
            next.splice(range, body);
        }
        xml = declare(&next, &namespaces).map_err(|message| error(partials[0], message))?;
    }
    unreachable!("the loop returns by MAX_DEPTH")
}

fn diagnostic(tag: &ParsedTag, message: String) -> Diagnostic {
    Diagnostic {
        code: "E012",
        message,
        location: tag.location.clone(),
    }
}

fn error(tag: &ParsedTag, message: String) -> CoreError {
    CoreError::Template(vec![diagnostic(tag, message)])
}

/// The paragraph that holds `tag` and nothing else, directly in the body,
/// a table cell or a content control.
fn lone_paragraph(
    tree: &Tree,
    xml: &[u8],
    tags: &[ParsedTag],
    tag: &ParsedTag,
) -> Result<usize, String> {
    let inner = tree.containing(tag.range.start).unwrap_or(0);
    let alone = || {
        format!(
            "{} must be alone in its own paragraph (the sub-template's paragraphs replace it)",
            tag.text
        )
    };
    let paragraph = tree.nearest(inner, "p").ok_or_else(alone)?;
    let parent = tree.elements[paragraph].parent.map_or("", |p| tree.name(p));
    if !BLOCK_PARENTS.contains(&parent) {
        return Err(format!(
            "{} must be in a paragraph of the body, a table cell or a content control, not inside a text box or field",
            tag.text
        ));
    }
    let range = tree.elements[paragraph].range();
    let ends_section = tree.children[paragraph].iter().any(|&c| {
        tree.name(c) == "pPr" && tree.children[c].iter().any(|&g| tree.name(g) == "sectPr")
    });
    if ends_section {
        return Err(format!(
            "{} is in the paragraph that ends a section (it holds the page setup); put it in a paragraph of its own before that one",
            tag.text
        ));
    }
    let inside = |r: &std::ops::Range<usize>| range.start <= r.start && r.end <= range.end;
    let other_tag = tags
        .iter()
        .any(|t| t.range != tag.range && inside(&t.range));
    let other_content = tree.barriers.iter().any(|b| range.contains(b));
    let other_text = tree.texts.iter().filter(|(_, t)| inside(t)).any(|(_, t)| {
        t.clone()
            .any(|at| !tag.range.contains(&at) && !xml[at].is_ascii_whitespace())
    });
    if other_tag || other_content || other_text {
        return Err(alone());
    }
    Ok(paragraph)
}

struct Body {
    xml: Vec<u8>,
    /// `xmlns:` declarations of the sub-template's root.
    namespaces: Vec<(String, String)>,
}

/// The block content of a sub-template's body: everything but its final
/// `w:sectPr` (the main document keeps its own page setup).
fn body_of(name: &str, bytes: &[u8], limits: &Limits) -> Result<Body, String> {
    let package = Package::read(bytes, limits)
        .map_err(|e| format!("sub-template \"{name}\" is not a usable .docx: {e}"))?;
    let main = package
        .main_document()
        .map_err(|e| format!("sub-template \"{name}\": {e}"))?;
    let xml = package
        .part(&main)
        .ok_or_else(|| format!("sub-template \"{name}\" has no document part"))?;
    let tree = scan(&main, xml).map_err(|e| format!("sub-template \"{name}\": {e}"))?;
    let body = (0..tree.elements.len())
        .find(|&i| tree.name(i) == "body")
        .ok_or_else(|| format!("sub-template \"{name}\" has no body"))?;
    let children: Vec<usize> = tree.children[body]
        .iter()
        .copied()
        .filter(|&c| tree.name(c) != "sectPr")
        .collect();
    let content = match (children.first(), children.last()) {
        (Some(&first), Some(&last)) => &xml[tree.elements[first].start..tree.elements[last].end],
        _ => &[][..],
    };
    let namespaces = root_namespaces(xml)?;
    check_content(name, content, &namespaces)?;
    Ok(Body {
        xml: content.to_vec(),
        namespaces,
    })
}

/// What a sub-template may not hold yet: anything pointing at its own
/// package (pictures, links, headers: relationship ids) or numbering
/// definitions (`w:numId`), which the main template does not have.
fn check_content(
    name: &str,
    content: &[u8],
    namespaces: &[(String, String)],
) -> Result<(), String> {
    let prefix = |uri: &str| {
        namespaces
            .iter()
            .filter(|(_, u)| u == uri)
            .map(|(p, _)| format!("{p}:"))
            .collect::<Vec<_>>()
    };
    let (relationship, wordml) = (prefix(RELATIONSHIPS), prefix(WORDML));
    let mut reader = Reader::from_reader(content);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let element = e.name().as_ref().to_string();
                for attribute in e.attributes().flatten() {
                    let key = attribute.key.as_ref().to_string();
                    if relationship.iter().any(|p| key.starts_with(p.as_str())) {
                        return Err(format!(
                            "sub-template \"{name}\" has a picture, link or other reference to its own files ({element}), which sub-templates cannot carry yet; put it in the main template"
                        ));
                    }
                    let is_num_id = wordml.iter().any(|p| element == format!("{p}numId"))
                        && wordml.iter().any(|p| key == format!("{p}val"));
                    if is_num_id && attribute.value.as_ref() != "0" {
                        return Err(format!(
                            "sub-template \"{name}\" has a numbered or bulleted list of its own, which sub-templates cannot carry yet; use a list style defined in the main template"
                        ));
                    }
                }
            }
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => {
                return Err(format!(
                    "sub-template \"{name}\" is not well-formed XML: {e}"
                ));
            }
        }
    }
}

/// `xmlns:prefix="uri"` declarations on the root element.
fn root_namespaces(xml: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                return Ok(e
                    .attributes()
                    .flatten()
                    .filter_map(|a| {
                        let key = a.key.as_ref().to_string();
                        let prefix = key.strip_prefix("xmlns:")?.to_string();
                        Some((prefix, a.value.to_string()))
                    })
                    .collect());
            }
            Ok(Event::Eof) => return Ok(Vec::new()),
            Ok(_) => {}
            Err(e) => return Err(format!("not well-formed XML: {e}")),
        }
    }
}

/// Adds to the main document's root the declarations its new content needs.
fn declare(xml: &[u8], needed: &[(String, String)]) -> Result<Vec<u8>, String> {
    let present = root_namespaces(xml)?;
    let mut missing: Vec<&(String, String)> = Vec::new();
    for pair in needed {
        match present.iter().find(|(p, _)| *p == pair.0) {
            Some((_, uri)) if *uri != pair.1 => {
                return Err(format!(
                    "a sub-template uses the prefix \"{}\" for {}, but the main template uses it for {uri}",
                    pair.0, pair.1
                ));
            }
            Some(_) => {}
            None if !missing.iter().any(|m| m.0 == pair.0) => missing.push(pair),
            None => {}
        }
    }
    if missing.is_empty() {
        return Ok(xml.to_vec());
    }
    // The end of the root's start tag: the first '>' after it begins
    // (attribute values cannot hold a raw '>' in what Word writes, and
    // quick-xml tells us where the tag ends).
    let mut reader = Reader::from_reader(xml);
    let end = loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => {
                break usize::try_from(reader.buffer_position()).unwrap_or(0) - 1;
            }
            Ok(Event::Eof) => return Ok(xml.to_vec()),
            Ok(_) => {}
            Err(e) => return Err(format!("not well-formed XML: {e}")),
        }
    };
    let declarations: String = missing
        .iter()
        .map(|(p, uri)| format!(" xmlns:{p}=\"{}\"", uri.replace('"', "&quot;")))
        .collect();
    let mut out = Vec::with_capacity(xml.len() + declarations.len());
    out.extend_from_slice(&xml[..end]);
    out.extend_from_slice(declarations.as_bytes());
    out.extend_from_slice(&xml[end..]);
    Ok(out)
}
