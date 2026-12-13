//! Turning skips, patches, leaves and planned blocks into the IR node tree.

use std::ops::Range;

use super::scope::{Header, Planned};
use super::{Branch, Event, Node};
use crate::Diagnostic;

fn contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn event_range(event: &Event) -> &Range<usize> {
    match event {
        Event::Skip(r) | Event::Patch(r, _) | Event::Leaf(r, _) => r,
    }
}

/// A block with its children: events and nested blocks, per branch.
struct Built {
    plan: Planned,
    branches: Vec<Vec<Item>>,
}

enum Item {
    Event(Event),
    Block(usize),
}

pub(super) fn assemble(
    xml: &[u8],
    events: Vec<Event>,
    blocks: Vec<Planned>,
) -> Result<Vec<Node>, Vec<Diagnostic>> {
    let skips = merged_skips(&events);
    let mut blocks: Vec<Planned> = blocks
        .into_iter()
        .filter(|b| !skips.iter().any(|s| contains(s, &b.range)))
        .collect();
    blocks.sort_by_key(|b| (b.range.start, std::cmp::Reverse(b.range.end), b.depth));

    // Parent of each block: the innermost earlier block containing it.
    let mut built: Vec<Built> = Vec::with_capacity(blocks.len());
    let mut top: Vec<Item> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for plan in blocks {
        while let Some(&last) = stack.last() {
            if contains(&built[last].plan.range, &plan.range) {
                break;
            }
            if overlaps(&built[last].plan.range, &plan.range) {
                return Err(vec![overlap(&plan)]);
            }
            stack.pop();
        }
        let index = built.len();
        let branches = plan.branches.iter().map(|_| Vec::new()).collect();
        built.push(Built { plan, branches });
        match stack.last() {
            Some(&parent) => {
                let slot = branch_of(&built[parent].plan, &built[index].plan.range)
                    .ok_or_else(|| vec![overlap(&built[index].plan)])?;
                built[parent].branches[slot].push(Item::Block(index));
            }
            None => top.push(Item::Block(index)),
        }
        stack.push(index);
    }

    // Skips are placed merged; anything else inside a skip disappears.
    let placed = events
        .into_iter()
        .filter(|e| !matches!(e, Event::Skip(_)))
        .filter(|e| !skips.iter().any(|s| contains(s, event_range(e))))
        .chain(skips.iter().cloned().map(Event::Skip));
    for event in placed {
        let range = event_range(&event).clone();
        if let Some(block) = built
            .iter()
            .find(|b| overlaps(&b.plan.range, &range) && !contains(&b.plan.range, &range))
        {
            return Err(vec![overlap(&block.plan)]);
        }
        // Blocks are in document order, parents first: the last match is the innermost.
        match built.iter().rposition(|b| contains(&b.plan.range, &range)) {
            Some(index) => {
                // Outside every branch means inside an `else` unit, which is dropped.
                if let Some(slot) = branch_of(&built[index].plan, &range) {
                    built[index].branches[slot].push(Item::Event(event));
                }
            }
            None => top.push(Item::Event(event)),
        }
    }

    let mut cache: Vec<Option<Built>> = built.into_iter().map(Some).collect();
    Ok(emit(xml, 0..xml.len(), top, &mut cache))
}

/// Union of overlapping skips, sorted.
fn merged_skips(events: &[Event]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = events
        .iter()
        .filter_map(|e| match e {
            Event::Skip(r) => Some(r.clone()),
            _ => None,
        })
        .collect();
    ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

fn branch_of(plan: &Planned, range: &Range<usize>) -> Option<usize> {
    plan.branches.iter().position(|b| contains(b, range))
}

fn overlap(plan: &Planned) -> Diagnostic {
    Diagnostic {
        code: "E005",
        message: "this block overlaps another block once paragraphs and rows are taken into account; put the tags of each block in their own paragraphs or rows".into(),
        location: plan.location.clone(),
    }
}

fn start_of(item: &Item, cache: &[Option<Built>]) -> usize {
    match item {
        Item::Event(event) => event_range(event).start,
        Item::Block(index) => cache[*index].as_ref().map_or(0, |b| b.plan.range.start),
    }
}

fn emit(
    xml: &[u8],
    range: Range<usize>,
    mut items: Vec<Item>,
    cache: &mut [Option<Built>],
) -> Vec<Node> {
    items.sort_by_key(|item| start_of(item, cache));
    let mut nodes: Vec<Node> = Vec::new();
    let mut cursor = range.start;
    for item in items {
        let start = start_of(&item, cache);
        push_static(&mut nodes, &xml[cursor.min(start)..start]);
        cursor = cursor.max(start);
        match item {
            Item::Event(Event::Skip(r)) => cursor = cursor.max(r.end),
            Item::Event(Event::Patch(r, bytes)) => {
                push_static(&mut nodes, &bytes);
                cursor = cursor.max(r.end);
            }
            Item::Event(Event::Leaf(r, node)) => {
                nodes.push(node);
                cursor = cursor.max(r.end);
            }
            Item::Block(index) => {
                let Some(block) = cache[index].take() else {
                    continue;
                };
                cursor = cursor.max(block.plan.range.end);
                nodes.push(block_node(xml, block, cache));
            }
        }
    }
    push_static(&mut nodes, &xml[cursor.min(range.end)..range.end]);
    nodes
}

fn block_node(xml: &[u8], block: Built, cache: &mut [Option<Built>]) -> Node {
    let Built { plan, branches } = block;
    let mut bodies: Vec<Vec<Node>> = plan
        .branches
        .iter()
        .cloned()
        .zip(branches)
        .map(|(range, items)| emit(xml, range, items, cache))
        .collect();
    match plan.header {
        Header::Each {
            list,
            item,
            index,
            merge,
        } => {
            let empty = if bodies.len() > 1 {
                bodies.pop().unwrap_or_default()
            } else {
                Vec::new()
            };
            let body = bodies.pop().unwrap_or_default();
            Node::Each {
                list,
                item,
                index,
                scope: plan.scope,
                body,
                empty,
                merge: merge.map(Box::new),
            }
        }
        Header::If {
            conditions,
            has_else,
        } => {
            let otherwise = if has_else {
                bodies.pop().unwrap_or_default()
            } else {
                Vec::new()
            };
            let branches = conditions
                .into_iter()
                .zip(bodies)
                .map(|(cond, body)| Branch { cond, body })
                .collect();
            Node::If {
                scope: plan.scope,
                branches,
                otherwise,
            }
        }
    }
}

fn push_static(nodes: &mut Vec<Node>, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if let Some(Node::Static(last)) = nodes.last_mut() {
        last.extend_from_slice(bytes);
    } else {
        nodes.push(Node::Static(bytes.to_vec()));
    }
}
