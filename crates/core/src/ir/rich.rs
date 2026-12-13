//! Where a `{{~…}}` tag stands: the formatting of its run, and whether it is
//! alone in a plain paragraph it may replace with several.

use std::ops::Range;

use quick_xml::escape::unescape;

use super::Node;
use super::tree::Tree;
use crate::syntax::Path;

/// Paragraph children allowed besides the tag's run for the tag to take the
/// whole paragraph. Anything else (bookmarks, other runs with content,
/// content controls, fields) keeps the tag inside the paragraph.
const PARAGRAPH_CHILDREN: &[&str] = &["pPr", "r", "proofErr"];
/// Run children allowed in that paragraph.
const RUN_CHILDREN: &[&str] = &["rPr", "t", "lastRenderedPageBreak"];

/// The node for the tag at `range`, and the bytes it replaces: the tag, or
/// the whole paragraph. `others` are the ranges of the part's other tags.
pub(super) fn node(
    xml: &[u8],
    tree: &Tree,
    path: &Path,
    tag_text: &str,
    range: &Range<usize>,
    others: &[Range<usize>],
) -> (Range<usize>, Node) {
    let run = tree
        .containing(range.start)
        .and_then(|i| tree.nearest(i, "r"));
    let run_props = run
        .and_then(|r| child(tree, r, "rPr"))
        .map(|p| inner(xml, tree, p).to_vec())
        .unwrap_or_default();
    let links = run.is_some_and(|r| {
        tree.chain(r)
            .iter()
            .all(|&a| !matches!(tree.name(a), "hyperlink" | "fldSimple"))
    });
    let paragraph = run.and_then(|r| alone(xml, tree, r, tag_text, range, others));
    let width = run.map_or(0, |r| available_width(xml, tree, r));
    let node = |paragraph| Node::RichText {
        path: path.clone(),
        run: run_props.clone(),
        paragraph,
        links,
        width,
    };
    match paragraph {
        Some(p) => {
            let props = child(tree, p, "pPr")
                .map(|pp| inner(xml, tree, pp).to_vec())
                .unwrap_or_default();
            (tree.elements[p].range(), node(Some(props)))
        }
        None => (range.clone(), node(None)),
    }
}

/// The paragraph holding run `r` if the tag is all it shows and the
/// paragraph can be replaced as a whole.
fn alone(
    xml: &[u8],
    tree: &Tree,
    r: usize,
    tag_text: &str,
    range: &Range<usize>,
    others: &[Range<usize>],
) -> Option<usize> {
    let p = tree.elements[r].parent?;
    if tree.name(p) != "p" {
        return None;
    }
    let element = &tree.elements[p];
    let inside = |at: usize| element.start <= at && at < element.end;
    if others.iter().any(|o| o != range && inside(o.start)) {
        return None;
    }
    if child(tree, p, "pPr").is_some_and(|pp| child(tree, pp, "sectPr").is_some()) {
        return None; // the paragraph ends a section: its page setup must stay
    }
    let children = &tree.children[p];
    let plain = children.iter().all(|&c| {
        PARAGRAPH_CHILDREN.contains(&tree.name(c))
            && (tree.name(c) != "r"
                || tree.children[c]
                    .iter()
                    .all(|&rc| RUN_CHILDREN.contains(&tree.name(rc))))
    });
    if !plain {
        return None;
    }
    let text: String = tree
        .texts
        .iter()
        .filter(|(_, content)| inside(content.start))
        .map(|(_, content)| String::from_utf8_lossy(&xml[content.clone()]).into_owned())
        .collect();
    let text = unescape(&text).ok()?;
    (text.trim() == tag_text).then_some(p)
}

/// Default left and right cell margins together, in twips.
const CELL_MARGINS: u32 = 216;

/// The text width at element `at`: its table cell's width less the cell
/// margins, or the page width less the page margins of the part's last
/// section; 0 when neither is given in twips.
fn available_width(xml: &[u8], tree: &Tree, at: usize) -> u32 {
    if let Some(tc) = tree.nearest(at, "tc") {
        return child(tree, tc, "tcPr")
            .and_then(|pr| child(tree, pr, "tcW"))
            .filter(|&w| attribute(xml, tree, w, "type").is_none_or(|t| t == "dxa"))
            .and_then(|w| number(xml, tree, w, "w"))
            .map_or(0, |w| w.saturating_sub(CELL_MARGINS));
    }
    let Some(section) = tree.elements.iter().rposition(|e| e.name == "sectPr") else {
        return 0;
    };
    let page = child(tree, section, "pgSz").and_then(|s| number(xml, tree, s, "w"));
    let margins = child(tree, section, "pgMar").map(|m| {
        number(xml, tree, m, "left").unwrap_or(0) + number(xml, tree, m, "right").unwrap_or(0)
    });
    page.map_or(0, |p| p.saturating_sub(margins.unwrap_or(0)))
}

fn number(xml: &[u8], tree: &Tree, index: usize, name: &str) -> Option<u32> {
    attribute(xml, tree, index, name)?.parse().ok()
}

/// Value of attribute `name` (any prefix) in element `index`'s start tag.
fn attribute(xml: &[u8], tree: &Tree, index: usize, name: &str) -> Option<String> {
    let element = &tree.elements[index];
    let tag = String::from_utf8_lossy(&xml[element.start..element.open_end]);
    tag.split_whitespace().skip(1).find_map(|attr| {
        let (key, value) = attr.split_once('=')?;
        let local = key.rsplit(':').next()?;
        (local == name).then(|| {
            value
                .trim_end_matches(['/', '>'])
                .trim_matches(['"', '\''])
                .to_string()
        })
    })
}

fn child(tree: &Tree, parent: usize, name: &str) -> Option<usize> {
    tree.children[parent]
        .iter()
        .copied()
        .find(|&c| tree.name(c) == name)
}

/// An element's content, between its start and end tags.
fn inner<'x>(xml: &'x [u8], tree: &Tree, index: usize) -> &'x [u8] {
    let element = &tree.elements[index];
    if element.open_end >= element.end {
        return &[];
    }
    let body = &xml[element.open_end..element.end];
    let close = body.iter().rposition(|&b| b == b'<').unwrap_or(body.len());
    &body[..close]
}
