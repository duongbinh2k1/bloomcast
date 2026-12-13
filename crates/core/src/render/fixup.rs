//! Repairs after rendering: repeated content duplicates IDs Word expects to be
//! unique, and loops that render nothing can leave cells without a paragraph
//! or tables without a row (`docs/en/DESIGN.md` §Pitfalls).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::ir::tree::{self, Tree};

/// Word rejects `w14:paraId`/`w14:textId` values at or above 0x80000000.
const MAX_PARA_ID: u32 = 0x8000_0000;
/// Word truncates bookmark names longer than this.
const MAX_BOOKMARK_NAME: usize = 40;

/// Returns an error message if the rendered XML cannot be read back (a bloomcast bug).
pub(super) fn fix(part: &str, xml: &[u8]) -> Result<Vec<u8>, String> {
    if crate::normalize::drawingml(part) {
        // A text body must hold a paragraph; DrawingML table cells hold a
        // text body, and an empty table stays (its frame would be left empty).
        let tree = tree::scan(part, xml).map_err(|e| e.to_string())?;
        return Ok(apply(xml, fill_empty_containers(xml, &tree, &["txBody"])));
    }
    let xml = unique_ids(xml)?;
    let tree = tree::scan(part, &xml).map_err(|e| e.to_string())?;
    let empty_tables = remove_empty_tables(&tree);
    // Byte offsets only move when a table went: otherwise the tree still fits.
    let (xml, tree) = if empty_tables.is_empty() {
        (xml, tree)
    } else {
        let xml = apply(&xml, empty_tables);
        let tree = tree::scan(part, &xml).map_err(|e| e.to_string())?;
        (xml, tree)
    };
    Ok(apply(
        &xml,
        fill_empty_containers(&xml, &tree, &["tc", "txbxContent"]),
    ))
}

/// Replaces byte ranges; edits inside an earlier edit are ignored.
fn apply(xml: &[u8], mut edits: Vec<(Range<usize>, Vec<u8>)>) -> Vec<u8> {
    if edits.is_empty() {
        return xml.to_vec();
    }
    edits.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut out = Vec::with_capacity(xml.len());
    let mut cursor = 0;
    for (range, bytes) in edits {
        if range.start < cursor {
            continue;
        }
        out.extend_from_slice(&xml[cursor..range.start]);
        out.extend_from_slice(&bytes);
        cursor = range.end;
    }
    out.extend_from_slice(&xml[cursor..]);
    out
}

// ---------- empty tables and cells ----------

fn remove_empty_tables(tree: &Tree) -> Vec<(Range<usize>, Vec<u8>)> {
    let has_row: HashSet<usize> = (0..tree.elements.len())
        .filter(|&i| tree.name(i) == "tr")
        .filter_map(|row| {
            tree.elements[row]
                .parent
                .and_then(|p| tree.nearest(p, "tbl"))
        })
        .collect();
    (0..tree.elements.len())
        .filter(|&i| tree.name(i) == "tbl" && !has_row.contains(&i))
        .map(|i| (tree.elements[i].range(), Vec::new()))
        .collect()
}

/// Cells and text boxes must hold a paragraph and end with one (not a table).
fn fill_empty_containers(
    xml: &[u8],
    tree: &Tree,
    containers: &[&str],
) -> Vec<(Range<usize>, Vec<u8>)> {
    let mut edits = Vec::new();
    for (index, element) in tree.elements.iter().enumerate() {
        if !containers.contains(&element.name.as_str()) {
            continue;
        }
        let last_block = tree.children[index]
            .iter()
            .rev()
            .find(|&&c| matches!(tree.name(c), "p" | "tbl" | "sdt" | "customXml"));
        if last_block.is_some_and(|&c| tree.name(c) != "tbl") {
            continue;
        }
        // `p:txBody` (a shape's text) holds DrawingML paragraphs: `a:p`.
        let prefix = if element.name == "txBody" {
            "a:".to_string()
        } else {
            prefix_of(&xml[element.start..element.open_end])
        };
        let paragraph = format!("<{prefix}p/>").into_bytes();
        if element.open_end == element.end {
            // `<w:tc/>`: open it up.
            let open = &xml[element.start..element.end - 2];
            let name = String::from_utf8_lossy(&open[1..])
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            let rebuilt = [open, b">", &paragraph, format!("</{name}>").as_bytes()].concat();
            edits.push((element.range(), rebuilt));
        } else {
            let close = xml[..element.end]
                .iter()
                .rposition(|&b| b == b'<')
                .unwrap_or(element.end);
            edits.push((close..close, paragraph));
        }
    }
    edits
}

/// `w:` from `<w:tc …>` (empty when unprefixed).
fn prefix_of(start_tag: &[u8]) -> String {
    let name_end = start_tag
        .iter()
        .position(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        .unwrap_or(start_tag.len());
    let name = &start_tag[1.min(name_end)..name_end];
    name.iter()
        .position(|&b| b == b':')
        .map_or(String::new(), |colon| {
            String::from_utf8_lossy(&name[..=colon]).into_owned()
        })
}

// ---------- unique IDs ----------

/// Every ID-bearing attribute of interest, as `(element, attribute)` local names.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    ParaId,
    TextId,
    DocPr,
    BookmarkId,
    BookmarkName,
}

fn kind_of(element: &str, attribute: &str) -> Option<Kind> {
    match (element, attribute) {
        (_, "paraId") => Some(Kind::ParaId),
        (_, "textId") => Some(Kind::TextId),
        ("docPr", "id") => Some(Kind::DocPr),
        ("bookmarkStart" | "bookmarkEnd", "id") => Some(Kind::BookmarkId),
        ("bookmarkStart", "name") => Some(Kind::BookmarkName),
        _ => None,
    }
}

struct Attr {
    kind: Kind,
    element: String,
    /// Qualified name as written, e.g. `w14:paraId`.
    name: String,
    value: String,
}

/// Cheap test before reading attributes: every kind in [`kind_of`] is an
/// attribute ending in `Id` or an element named `docPr` or `bookmark…`.
fn may_hold_id(tag: &BytesStart) -> bool {
    let name = tag.local_name().into_inner();
    name == "docPr" || name.starts_with("bookmark") || tag.attributes_raw().contains("Id=")
}

fn attributes(tag: &BytesStart) -> Vec<Attr> {
    let element = tag.local_name().into_inner().to_string();
    tag.attributes()
        .flatten()
        .filter_map(|a| {
            let kind = kind_of(&element, a.key.local_name().into_inner())?;
            let value = a.value.to_string();
            Some(Attr {
                kind,
                element: element.clone(),
                name: a.key.into_inner().to_string(),
                value,
            })
        })
        .collect()
}

/// Calls `visit` with the byte range of every start tag and its ID attributes.
fn each_tag(xml: &[u8], mut visit: impl FnMut(Range<usize>, Vec<Attr>)) -> Result<(), String> {
    let mut reader = Reader::from_reader(xml);
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(tag) | Event::Empty(tag) => {
                let after = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
                if !may_hold_id(&tag) {
                    continue;
                }
                let attrs = attributes(&tag);
                if !attrs.is_empty() {
                    visit(before..after, attrs);
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

#[derive(Default)]
struct Ids {
    /// Values seen anywhere in the part, per kind.
    taken: HashMap<Kind, HashSet<String>>,
    /// Values already used by an earlier element, per kind.
    used: HashMap<Kind, HashSet<String>>,
    next_number: HashMap<Kind, u64>,
    next_hex: u32,
    /// Current replacement of each bookmark ID, for its `bookmarkEnd`.
    bookmark: HashMap<String, String>,
}

impl Ids {
    fn fresh_number(&mut self, kind: Kind) -> String {
        let taken = self.taken.entry(kind).or_default();
        let next = self.next_number.entry(kind).or_insert_with(|| {
            taken
                .iter()
                .filter_map(|v| v.parse::<u64>().ok())
                .max()
                .map_or(1, |m| m + 1)
        });
        let value = next.to_string();
        *next += 1;
        taken.insert(value.clone());
        value
    }

    fn fresh_hex(&mut self, kind: Kind) -> String {
        let taken = self.taken.entry(kind).or_default();
        loop {
            self.next_hex = (self.next_hex + 1) % MAX_PARA_ID;
            let value = format!("{:08X}", self.next_hex);
            if taken.insert(value.clone()) {
                return value;
            }
        }
    }

    fn fresh_name(&mut self, base: &str) -> String {
        let taken = self.taken.entry(Kind::BookmarkName).or_default();
        let stem: String = base.chars().take(MAX_BOOKMARK_NAME - 4).collect();
        (2..)
            .map(|n| format!("{stem}_{n}"))
            .find(|candidate| !taken.contains(candidate))
            .inspect(|name| {
                taken.insert(name.clone());
            })
            .unwrap_or_default()
    }

    /// The value this attribute should have; `None` keeps it.
    fn replacement(&mut self, attr: &Attr) -> Option<String> {
        if attr.kind == Kind::BookmarkId && attr.element == "bookmarkEnd" {
            return self
                .bookmark
                .get(&attr.value)
                .filter(|v| **v != attr.value)
                .cloned();
        }
        let first_use = self
            .used
            .entry(attr.kind)
            .or_default()
            .insert(attr.value.clone());
        let new = match attr.kind {
            _ if first_use => None,
            Kind::ParaId | Kind::TextId => Some(self.fresh_hex(attr.kind)),
            Kind::DocPr | Kind::BookmarkId => Some(self.fresh_number(attr.kind)),
            Kind::BookmarkName => Some(self.fresh_name(&attr.value)),
        };
        if attr.kind == Kind::BookmarkId {
            self.bookmark.insert(
                attr.value.clone(),
                new.clone().unwrap_or_else(|| attr.value.clone()),
            );
        }
        new
    }
}

fn unique_ids(xml: &[u8]) -> Result<Vec<u8>, String> {
    let mut tags = Vec::new();
    each_tag(xml, |range, attrs| tags.push((range, attrs)))?;
    let mut ids = Ids::default();
    for (_, attrs) in &tags {
        for attr in attrs {
            ids.taken
                .entry(attr.kind)
                .or_default()
                .insert(attr.value.clone());
        }
    }
    let mut edits = Vec::new();
    for (range, attrs) in tags {
        let mut tag = xml[range.clone()].to_vec();
        let mut changed = false;
        for attr in &attrs {
            if let Some(value) = ids.replacement(attr) {
                tag = set_attribute(&tag, attr.name.as_bytes(), &value);
                changed = true;
            }
        }
        if changed {
            edits.push((range, tag));
        }
    }
    Ok(apply(xml, edits))
}

/// Replaces the value of attribute `name` in a start tag (values here need no escaping
/// beyond what a bookmark name may hold).
fn set_attribute(tag: &[u8], name: &[u8], value: &str) -> Vec<u8> {
    let mut at = 0;
    while let Some(offset) = tag[at..].windows(name.len()).position(|w| w == name) {
        let start = at + offset;
        let after = start + name.len();
        let preceded = start > 0 && tag[start - 1].is_ascii_whitespace();
        let rest = &tag[after..];
        let eq = rest.iter().position(|b| !b.is_ascii_whitespace());
        if preceded && eq.is_some_and(|e| rest[e] == b'=') {
            let eq = after + eq.unwrap_or(0);
            let quote_at = eq
                + 1
                + tag[eq + 1..]
                    .iter()
                    .position(|b| *b == b'"' || *b == b'\'')
                    .unwrap_or(0);
            let quote = tag[quote_at];
            let end = quote_at
                + 1
                + tag[quote_at + 1..]
                    .iter()
                    .position(|b| *b == quote)
                    .unwrap_or(0);
            let escaped = value
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('"', "&quot;");
            return [&tag[..=quote_at], escaped.as_bytes(), &tag[end..]].concat();
        }
        at = after;
    }
    tag.to_vec()
}
