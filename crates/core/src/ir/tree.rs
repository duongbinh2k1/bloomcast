//! Element tree of a part with byte ranges, for scope detection.

use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::CoreError;

#[derive(Debug)]
pub(crate) struct Element {
    pub name: String,
    pub start: usize,
    /// End of the start tag (= `end` for empty elements).
    pub open_end: usize,
    pub end: usize,
    pub parent: Option<usize>,
}

impl Element {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// Run children that are neither text nor visible content.
const NOT_CONTENT: &[&str] = &[
    "rPr",
    "t",
    "delText",
    "instrText",
    "delInstrText",
    "lastRenderedPageBreak",
];

#[derive(Debug, Default)]
pub(crate) struct Tree {
    /// In document order (by start).
    pub elements: Vec<Element>,
    pub children: Vec<Vec<usize>>,
    /// `<w:t>` elements of runs, with their content range.
    pub texts: Vec<(usize, Range<usize>)>,
    /// Start of every non-text run content (tab, break, drawing, field char…).
    pub barriers: Vec<usize>,
}

pub(crate) fn scan(part: &str, xml: &[u8]) -> Result<Tree, CoreError> {
    let mut reader = Reader::from_reader(xml);
    let mut tree = Tree::default();
    let mut stack: Vec<usize> = Vec::new();
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let event = reader.read_event().map_err(|e| CoreError::xml(part, e))?;
        let after = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let empty =
                    after > before && xml.get(after.saturating_sub(2)..after) == Some(b"/>");
                let index = tree.push(
                    e.local_name().into_inner().to_string(),
                    before..after,
                    stack.last().copied(),
                );
                if empty {
                    tree.close(index, before, after);
                } else {
                    stack.push(index);
                }
            }
            Event::End(_) => {
                let index = stack
                    .pop()
                    .ok_or_else(|| CoreError::xml(part, "unexpected closing tag"))?;
                tree.close(index, before, after);
            }
            Event::DocType(_) => return Err(CoreError::xml(part, "DOCTYPE is not allowed")),
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(CoreError::xml(part, "unexpected end of document"));
    }
    Ok(tree)
}

impl Tree {
    fn push(&mut self, name: String, tag: Range<usize>, parent: Option<usize>) -> usize {
        let index = self.elements.len();
        let parent_is_run = parent.is_some_and(|p| self.elements[p].name == "r");
        if parent_is_run && !NOT_CONTENT.contains(&name.as_str()) {
            self.barriers.push(tag.start);
        }
        self.elements.push(Element {
            name,
            start: tag.start,
            open_end: tag.end,
            end: tag.end,
            parent,
        });
        self.children.push(Vec::new());
        if let Some(p) = parent {
            self.children[p].push(index);
        }
        index
    }

    fn close(&mut self, index: usize, before: usize, after: usize) {
        let in_run = self.elements[index]
            .parent
            .is_some_and(|p| self.elements[p].name == "r");
        let element = &mut self.elements[index];
        element.end = after;
        if element.name == "t" && in_run && element.open_end < before {
            let content = element.open_end..before;
            self.texts.push((index, content));
        }
    }

    /// Innermost element containing byte `at`.
    pub fn containing(&self, at: usize) -> Option<usize> {
        let mut index = self
            .elements
            .partition_point(|e| e.start <= at)
            .checked_sub(1)?;
        while at >= self.elements[index].end {
            index = self.elements[index].parent?;
        }
        Some(index)
    }

    /// `index` itself or its nearest ancestor named `name`.
    pub fn nearest(&self, index: usize, name: &str) -> Option<usize> {
        let mut current = Some(index);
        while let Some(i) = current {
            if self.elements[i].name == name {
                return Some(i);
            }
            current = self.elements[i].parent;
        }
        None
    }

    /// Ancestors of `index` from the root down to `index` itself.
    pub fn chain(&self, index: usize) -> Vec<usize> {
        let mut chain = vec![index];
        while let Some(parent) = self.elements[*chain.last().unwrap_or(&index)].parent {
            chain.push(parent);
        }
        chain.reverse();
        chain
    }

    /// Lowest common ancestor-or-self, and the children of it leading to `a` and `b`
    /// (`a`/`b` themselves when the ancestor is the other one or they are equal).
    pub fn common(&self, a: usize, b: usize) -> (usize, usize, usize) {
        let (ca, cb) = (self.chain(a), self.chain(b));
        let shared = ca.iter().zip(&cb).take_while(|(x, y)| x == y).count();
        let lca = ca[shared - 1];
        let below = |chain: &[usize]| chain.get(shared).copied().unwrap_or(lca);
        (lca, below(&ca), below(&cb))
    }

    pub fn name(&self, index: usize) -> &str {
        &self.elements[index].name
    }
}
