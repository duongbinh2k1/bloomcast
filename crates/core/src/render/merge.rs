//! Vertical cell merges for `{{#each … merge="field"}}` (`docs/en/guide/templates.md`
//! §3): once the loop's rows are rendered, consecutive rows with the same
//! key get `w:vMerge` on the chosen cells. The first row of a run keeps its
//! content (`restart`); the others continue the merge with an empty paragraph.

use std::ops::Range;

use serde_json::Value;

use crate::ir::tree::{Tree, scan};

/// `w:tcPr` children that come before `w:vMerge` (ECMA-376 order).
const BEFORE_VMERGE: &[&str] = &["cnfStyle", "tcW", "gridSpan", "hMerge", "vMerge"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Restart,
    Continue,
}

/// One rendered loop item: its bytes in the output and its key.
pub(super) struct Copy {
    pub range: Range<usize>,
    pub key: Option<Value>,
}

/// Rewrites `out[copies[0].start..]` with the merges applied. A row that
/// cannot be read is left as it is.
pub(super) fn apply(part: &str, out: &mut Vec<u8>, copies: &[Copy], cells: &[usize]) {
    let Some(first) = copies.first() else { return };
    let same = |a: &Copy, b: &Copy| a.key.is_some() && a.key == b.key;
    let roles: Vec<Option<Role>> = (0..copies.len())
        .map(|i| {
            let previous = i > 0 && same(&copies[i - 1], &copies[i]);
            let next = i + 1 < copies.len() && same(&copies[i], &copies[i + 1]);
            match (previous, next) {
                (true, _) => Some(Role::Continue),
                (false, true) => Some(Role::Restart),
                (false, false) => None,
            }
        })
        .collect();
    if roles.iter().all(Option::is_none) {
        return;
    }
    let start = first.range.start;
    let mut rebuilt = Vec::with_capacity(out.len() - start + 64 * copies.len());
    let mut cursor = start;
    for (copy, role) in copies.iter().zip(roles) {
        rebuilt.extend_from_slice(&out[cursor..copy.range.start]);
        let row = &out[copy.range.clone()];
        match role.and_then(|role| patch_row(part, row, cells, role)) {
            Some(patched) => rebuilt.extend_from_slice(&patched),
            None => rebuilt.extend_from_slice(row),
        }
        cursor = copy.range.end;
    }
    rebuilt.extend_from_slice(&out[cursor..]);
    out.truncate(start);
    out.extend_from_slice(&rebuilt);
}

/// The rendered row with `role` applied to its cells at `cells`.
fn patch_row(part: &str, row: &[u8], cells: &[usize], role: Role) -> Option<Vec<u8>> {
    let tree = scan(part, row).ok()?;
    let tr = (0..tree.elements.len()).find(|&i| tree.name(i) == "tr")?;
    let tcs: Vec<usize> = tree.children[tr]
        .iter()
        .copied()
        .filter(|&c| tree.name(c) == "tc")
        .collect();
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = cells
        .iter()
        .filter_map(|&i| tcs.get(i))
        .filter_map(|&tc| Some((tree.elements[tc].range(), patch_cell(&tree, row, tc, role)?)))
        .collect();
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = row.to_vec();
    for (range, bytes) in edits {
        out.splice(range, bytes);
    }
    Some(out)
}

fn patch_cell(tree: &Tree, xml: &[u8], tc: usize, role: Role) -> Option<Vec<u8>> {
    let cell = &tree.elements[tc];
    if cell.open_end == cell.end {
        return None;
    }
    let prefix = qualified_prefix(&xml[cell.start..cell.open_end]);
    let vmerge = match role {
        Role::Restart => format!(r#"<{prefix}vMerge {prefix}val="restart"/>"#),
        Role::Continue => format!("<{prefix}vMerge/>"),
    };
    let close = cell.start + xml[cell.start..cell.end].iter().rposition(|&b| b == b'<')?;
    let child = |name: &str| {
        tree.children[tc]
            .iter()
            .copied()
            .find(|&c| tree.name(c) == name)
    };
    let mut out = xml[cell.start..cell.open_end].to_vec();
    let rest = match child("tcPr") {
        Some(pr) => {
            out.extend_from_slice(&xml[cell.open_end..tree.elements[pr].start]);
            out.extend_from_slice(&with_vmerge(tree, xml, pr, &prefix, &vmerge)?);
            tree.elements[pr].end
        }
        None => {
            out.extend_from_slice(format!("<{prefix}tcPr>{vmerge}</{prefix}tcPr>").as_bytes());
            cell.open_end
        }
    };
    match role {
        Role::Restart => out.extend_from_slice(&xml[rest..close]),
        Role::Continue => {
            // One empty paragraph, with the first paragraph's properties so
            // the row keeps its height and alignment.
            let properties = child("p")
                .and_then(|p| {
                    tree.children[p]
                        .iter()
                        .copied()
                        .find(|&c| tree.name(c) == "pPr")
                })
                .map(|pr| &xml[tree.elements[pr].range()])
                .unwrap_or_default();
            out.extend_from_slice(format!("<{prefix}p>").as_bytes());
            out.extend_from_slice(properties);
            out.extend_from_slice(format!("</{prefix}p>").as_bytes());
        }
    }
    out.extend_from_slice(&xml[close..cell.end]);
    Some(out)
}

/// `w:tcPr` with `vmerge` in its place (replacing one already there).
fn with_vmerge(tree: &Tree, xml: &[u8], pr: usize, prefix: &str, vmerge: &str) -> Option<Vec<u8>> {
    let element = &tree.elements[pr];
    if element.open_end == element.end {
        return Some(format!("<{prefix}tcPr>{vmerge}</{prefix}tcPr>").into_bytes());
    }
    let children = &tree.children[pr];
    let existing = children.iter().copied().find(|&c| tree.name(c) == "vMerge");
    let (at, skip) = match existing {
        Some(v) => (tree.elements[v].start, tree.elements[v].end),
        None => {
            let at = children
                .iter()
                .copied()
                .find(|&c| !BEFORE_VMERGE.contains(&tree.name(c)))
                .map(|c| tree.elements[c].start)
                .unwrap_or(
                    element.start
                        + xml[element.start..element.end]
                            .iter()
                            .rposition(|&b| b == b'<')?,
                );
            (at, at)
        }
    };
    let mut out = xml[element.start..at].to_vec();
    out.extend_from_slice(vmerge.as_bytes());
    out.extend_from_slice(&xml[skip..element.end]);
    Some(out)
}

/// `w:` from `<w:tc …>` (empty when the element has no prefix).
fn qualified_prefix(open: &[u8]) -> String {
    let name: Vec<u8> = open
        .iter()
        .skip(1)
        .take_while(|b| !b.is_ascii_whitespace() && **b != b'>' && **b != b'/')
        .copied()
        .collect();
    let name = String::from_utf8_lossy(&name);
    name.rfind(':')
        .map_or_else(String::new, |at| name[..=at].to_string())
}
