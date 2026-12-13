//! Pairing block tags and resolving each block's scope into byte ranges
//! (`docs/04-template-syntax.md` §3, loop scope rules).

use std::collections::HashSet;
use std::ops::Range;

use super::tree::Tree;
use super::{Event, Scope};
use crate::syntax::{Expr, ParsedTag, Tag};
use crate::{Diagnostic, Location};

/// Parents that must keep at least one paragraph.
const KEEP_ONE_PARAGRAPH: &[&str] = &[
    "tc",
    "txbxContent",
    "hdr",
    "ftr",
    "footnote",
    "endnote",
    "comment",
];

/// What a block does, independent of where it is.
#[derive(Debug, Clone)]
pub(super) enum Header {
    Each {
        list: Expr,
        item: Option<String>,
        index: Option<String>,
        merge: Option<super::Merge>,
    },
    /// One condition per branch; `has_else` adds a last branch without one.
    If {
        conditions: Vec<Expr>,
        has_else: bool,
    },
}

/// A block with its resolved byte ranges.
#[derive(Debug, Clone)]
pub(super) struct Planned {
    pub header: Header,
    pub scope: Scope,
    pub range: Range<usize>,
    pub branches: Vec<Range<usize>>,
    /// Nesting depth in tag order (breaks ties between blocks with equal ranges).
    pub depth: usize,
    pub location: Location,
}

/// Where a block applies: its scope, byte range and branch ranges.
struct Extent {
    scope: Scope,
    range: Range<usize>,
    branches: Vec<Range<usize>>,
}

struct Block<'a> {
    open: &'a ParsedTag,
    elses: Vec<&'a ParsedTag>,
    close: &'a ParsedTag,
    depth: usize,
}

pub(super) struct Resolver<'a> {
    xml: &'a [u8],
    tree: &'a Tree,
    tags: &'a [ParsedTag],
    /// Byte ranges of control tags (block tags and comments).
    control: Vec<Range<usize>>,
    removable: HashSet<usize>,
}

pub(super) fn is_control(tag: &Tag) -> bool {
    !matches!(
        tag,
        Tag::Output { .. } | Tag::Image { .. } | Tag::RichText(_) | Tag::PageBreak
    )
}

impl<'a> Resolver<'a> {
    pub fn new(xml: &'a [u8], tree: &'a Tree, tags: &'a [ParsedTag]) -> Self {
        let control = tags
            .iter()
            .filter(|t| is_control(&t.tag))
            .map(|t| t.range.clone())
            .collect();
        let mut resolver = Self {
            xml,
            tree,
            tags,
            control,
            removable: HashSet::new(),
        };
        resolver.removable = resolver.removable_paragraphs();
        resolver
    }

    /// Skips for paragraphs left with nothing but control tags.
    pub fn paragraph_skips(&self) -> impl Iterator<Item = Event> + '_ {
        self.removable
            .iter()
            .map(|&p| Event::Skip(self.tree.elements[p].range()))
    }

    /// Resolves every block; returns planned blocks plus the skips they need.
    pub fn blocks(&self) -> Result<(Vec<Planned>, Vec<Event>), Vec<Diagnostic>> {
        let mut planned = Vec::new();
        let mut skips = Vec::new();
        let mut errors = Vec::new();
        for block in self.pair() {
            match self.resolve(&block, &mut skips) {
                Ok(plan) => planned.push(plan),
                Err(diagnostic) => errors.push(*diagnostic),
            }
        }
        if errors.is_empty() {
            Ok((planned, skips))
        } else {
            Err(errors)
        }
    }

    fn pair(&self) -> Vec<Block<'a>> {
        let mut stack: Vec<(&ParsedTag, Vec<&ParsedTag>)> = Vec::new();
        let mut blocks = Vec::new();
        for tag in self.tags {
            match tag.tag {
                Tag::Each { .. } | Tag::If { .. } | Tag::Unless { .. } => {
                    stack.push((tag, Vec::new()))
                }
                Tag::Else | Tag::ElseIf(_) => {
                    if let Some((_, elses)) = stack.last_mut() {
                        elses.push(tag);
                    }
                }
                Tag::Close(_) => {
                    if let Some((open, elses)) = stack.pop() {
                        blocks.push(Block {
                            open,
                            elses,
                            close: tag,
                            depth: stack.len(),
                        });
                    }
                }
                _ => {}
            }
        }
        blocks
    }

    // ---------- content tests ----------

    /// Whether `range` holds at least one control tag and nothing else visible.
    fn control_only(&self, range: &Range<usize>) -> bool {
        let inside = |r: &Range<usize>| range.start <= r.start && r.end <= range.end;
        if !self.control.iter().any(inside) || self.tree.barriers.iter().any(|b| range.contains(b))
        {
            return false;
        }
        self.tree
            .texts
            .iter()
            .filter(|(_, content)| inside(content))
            .all(|(_, content)| {
                content.clone().all(|at| {
                    self.control.iter().any(|c| c.contains(&at))
                        || self.xml[at].is_ascii_whitespace()
                })
            })
    }

    fn removable_paragraphs(&self) -> HashSet<usize> {
        let tree = self.tree;
        let mut removable: HashSet<usize> = (0..tree.elements.len())
            .filter(|&i| {
                tree.name(i) == "p"
                    && !self.ends_section(i)
                    && self.control_only(&tree.elements[i].range())
            })
            .collect();
        for (parent, children) in tree.children.iter().enumerate() {
            if !KEEP_ONE_PARAGRAPH.contains(&tree.name(parent)) {
                continue;
            }
            let paragraphs: Vec<usize> = children
                .iter()
                .copied()
                .filter(|&c| tree.name(c) == "p")
                .collect();
            let remaining_last = children
                .iter()
                .rev()
                .find(|c| !tree.name(**c).ends_with("Pr") && !removable.contains(c));
            let keeps_a_paragraph = paragraphs.iter().any(|p| !removable.contains(p));
            let ends_with_paragraph = remaining_last.is_some_and(|&c| tree.name(c) == "p");
            if !(keeps_a_paragraph && ends_with_paragraph)
                && let Some(last) = paragraphs.last()
            {
                removable.remove(last);
            }
        }
        removable
    }

    /// Whether paragraph `p` carries a section break (`w:pPr/w:sectPr`):
    /// removing it would merge two sections, so it stays even when it held
    /// only control tags.
    fn ends_section(&self, p: usize) -> bool {
        let tree = self.tree;
        tree.name(p) == "p"
            && tree.children[p].iter().any(|&c| {
                tree.name(c) == "pPr" && tree.children[c].iter().any(|&s| tree.name(s) == "sectPr")
            })
    }

    /// For `scope="section"`: every branch of `extent` ends with a paragraph
    /// carrying a section break, so each copy is a section of its own.
    fn branches_end_sections(&self, parent: Option<usize>, extent: &Extent) -> bool {
        let Some(parent) = parent else { return false };
        extent.branches.iter().all(|branch| {
            self.tree.children[parent]
                .iter()
                .copied()
                .rfind(|&c| {
                    let e = &self.tree.elements[c];
                    branch.start <= e.start && e.end <= branch.end
                })
                .is_some_and(|last| self.ends_section(last))
        })
    }

    fn unit_removable(&self, unit: usize) -> bool {
        match self.tree.name(unit) {
            "p" => self.removable.contains(&unit),
            "tr" | "sdt" => self.control_only(&self.tree.elements[unit].range()),
            _ => false,
        }
    }

    // ---------- scope resolution ----------

    fn paragraph_of(&self, tag: &ParsedTag) -> usize {
        let inner = self.tree.containing(tag.range.start).unwrap_or(0);
        self.tree.nearest(inner, "p").unwrap_or(inner)
    }

    fn error(&self, tag: &ParsedTag, message: String) -> Box<Diagnostic> {
        Box::new(Diagnostic {
            code: "E005",
            message,
            location: tag.location.clone(),
        })
    }

    fn resolve(&self, block: &Block, skips: &mut Vec<Event>) -> Result<Planned, Box<Diagnostic>> {
        let (open, close) = (block.open, block.close);
        let explicit = open
            .tag
            .options()
            .iter()
            .find(|o| o.name == "scope")
            .map(|o| o.value.as_str());
        let (po, pc) = (self.paragraph_of(open), self.paragraph_of(close));
        let (lca, uo, uc) = self.tree.common(po, pc);
        let table_unit = |u: usize| matches!(self.tree.name(u), "tbl" | "tr" | "tc");
        let resolved = match explicit {
            None if po == pc => return self.inline(block, po),
            None => match self.tree.name(lca) {
                "tc" | "tr" => {
                    let row = self.tree.nearest(lca, "tr").unwrap_or(lca);
                    self.units(block, Scope::Row, row, row, skips)
                }
                "tbl" => self.units(block, Scope::Row, uo, uc, skips),
                _ if table_unit(uo) || table_unit(uc) => Err(self.error(
                    open,
                    format!("{} and {} must both be inside the same table or both outside tables", open.text, close.text),
                )),
                _ => self.units(block, Scope::Paragraph, uo, uc, skips),
            },
            Some("inline") if po == pc => return self.inline(block, po),
            Some("inline") => Err(self.error(
                open,
                format!("scope=\"inline\" needs {} and {} in the same paragraph", open.text, close.text),
            )),
            Some("paragraph") if po == pc => self.units(block, Scope::Paragraph, po, po, skips),
            Some("paragraph") if matches!(self.tree.name(lca), "tr" | "tbl") || table_unit(uo) || table_unit(uc) => {
                Err(self.error(
                    open,
                    format!("scope=\"paragraph\" needs {} and {} in paragraphs of the same cell or outside tables", open.text, close.text),
                ))
            }
            Some("paragraph") => self.units(block, Scope::Paragraph, uo, uc, skips),
            Some("row") => {
                let rows = (self.tree.nearest(po, "tr"), self.tree.nearest(pc, "tr"));
                match rows {
                    (Some(ro), Some(rc)) if self.tree.elements[ro].parent == self.tree.elements[rc].parent => {
                        self.units(block, Scope::Row, ro, rc, skips)
                    }
                    _ => Err(self.error(
                        open,
                        format!("scope=\"row\" needs {} and {} in rows of the same table", open.text, close.text),
                    )),
                }
            }
            Some("table") => match (self.tree.nearest(po, "tbl"), self.tree.nearest(pc, "tbl")) {
                (Some(to), Some(tc)) if to == tc && block.elses.is_empty() => {
                    let range = self.tree.elements[to].range();
                    Ok(Extent { scope: Scope::Table, range: range.clone(), branches: vec![range] })
                }
                (Some(to), Some(tc)) if to == tc => Err(self.error(
                    block.elses[0],
                    format!("{} is not supported with scope=\"table\"", block.elses[0].text),
                )),
                _ => Err(self.error(
                    open,
                    format!("scope=\"table\" needs {} and {} in the same table", open.text, close.text),
                )),
            },
            Some("section") if matches!(self.tree.name(lca), "tc" | "tr" | "tbl") || table_unit(uo) || table_unit(uc) => {
                Err(self.error(
                    open,
                    format!("scope=\"section\" needs {} and {} outside tables", open.text, close.text),
                ))
            }
            Some("section") => {
                let extent = self.units(block, Scope::Section, uo, uc, skips)?;
                if self.branches_end_sections(self.tree.elements[uo].parent, &extent) {
                    Ok(extent)
                } else {
                    Err(self.error(
                        close,
                        format!(
                            "scope=\"section\" needs a section break on the last paragraph before {} (or on its own paragraph)",
                            close.text
                        ),
                    ))
                }
            }
            Some("slide") => Err(self.error(open, format!("{}: scope=\"slide\" is only allowed on a presentation slide", open.text))),
            Some(other) => Err(self.error(open, format!("scope=\"{other}\" is not supported yet"))),
        }?;
        let merge = self.merge(block, &resolved, skips)?;
        Ok(self.planned(block, resolved, merge))
    }

    /// `merge="field"`: the loop must repeat one table row, and the cells
    /// to merge are those showing the field (`{{field}}` or `{{alias.field}}`).
    fn merge(
        &self,
        block: &Block,
        extent: &Extent,
        skips: &[Event],
    ) -> Result<Option<super::Merge>, Box<Diagnostic>> {
        let open = block.open;
        let Tag::Each { item, .. } = &open.tag else {
            return Ok(None);
        };
        let Some(option) = open.tag.options().iter().find(|o| o.name == "merge") else {
            return Ok(None);
        };
        let key = match crate::syntax::parse_tag(&option.value) {
            Ok(Tag::Output {
                expr: expr @ Expr::Path(_),
                filters,
            }) if filters.is_empty() => expr,
            _ => {
                return Err(self.error(
                    open,
                    format!(
                        "merge=\"{}\" must name a field of the items, like merge=\"group\"",
                        option.value
                    ),
                ));
            }
        };
        let one_row = || {
            self.error(
                open,
                format!(
                    "merge= works on a loop that repeats one table row ({})",
                    open.text
                ),
            )
        };
        let body = extent.branches.first().ok_or_else(one_row)?;
        if extent.scope != Scope::Row {
            return Err(one_row());
        }
        let skipped = |r: &Range<usize>| {
            skips
                .iter()
                .any(|e| matches!(e, Event::Skip(s) if s.start <= r.start && r.end <= s.end))
        };
        let rows: Vec<usize> = (0..self.tree.elements.len())
            .filter(|&i| self.tree.name(i) == "tr")
            .filter(|&i| {
                let r = self.tree.elements[i].range();
                body.start <= r.start && r.end <= body.end && !skipped(&r)
            })
            .filter(|&i| {
                // Rows of nested tables are inside a row already counted.
                self.tree.chain(i)[..self.tree.chain(i).len() - 1]
                    .iter()
                    .all(|&a| {
                        self.tree.name(a) != "tr" || !body.contains(&self.tree.elements[a].start)
                    })
            })
            .collect();
        let [row] = rows[..] else {
            return Err(one_row());
        };
        let name = key.to_string();
        let names: Vec<String> = match item {
            Some(alias) => match name.strip_prefix(&format!("{alias}.")) {
                Some(bare) => vec![name.clone(), bare.to_string()],
                None => vec![name.clone(), format!("{alias}.{name}")],
            },
            None => vec![name.clone()],
        };
        let cells: Vec<usize> = self.tree.children[row]
            .iter()
            .filter(|&&c| self.tree.name(c) == "tc")
            .enumerate()
            .filter(|(_, c)| {
                let r = self.tree.elements[**c].range();
                self.tags.iter().any(|t| {
                    r.start <= t.range.start
                        && t.range.end <= r.end
                        && matches!(&t.tag, Tag::Output { expr, .. } if names.contains(&expr.to_string()))
                })
            })
            .map(|(i, _)| i)
            .collect();
        if cells.is_empty() {
            return Err(self.error(
                open,
                format!(
                    "merge=\"{}\": no cell of the repeated row shows {{{{{name}}}}}, so there is nothing to merge",
                    option.value
                ),
            ));
        }
        Ok(Some(super::Merge { key, cells }))
    }

    fn planned(
        &self,
        block: &Block,
        Extent {
            scope,
            range,
            branches,
        }: Extent,
        merge: Option<super::Merge>,
    ) -> Planned {
        let header = match &block.open.tag {
            Tag::Each {
                list, item, index, ..
            } => Header::Each {
                list: list.clone(),
                item: item.clone(),
                index: index.clone(),
                merge,
            },
            tag => {
                let first = match tag {
                    Tag::Unless { cond, .. } => Expr::Not(Box::new(cond.clone())),
                    Tag::If { cond, .. } => cond.clone(),
                    _ => Expr::Literal(crate::syntax::Literal::Bool(false)),
                };
                let mut conditions = vec![first];
                let mut has_else = false;
                for tag in &block.elses {
                    match &tag.tag {
                        Tag::ElseIf(cond) => conditions.push(cond.clone()),
                        _ => has_else = true,
                    }
                }
                Header::If {
                    conditions,
                    has_else,
                }
            }
        };
        Planned {
            header,
            scope,
            range,
            branches,
            depth: block.depth,
            location: block.open.location.clone(),
        }
    }

    /// Both tags (and every `else`) in paragraph `p`, under the same kind of element.
    fn inline(&self, block: &Block, p: usize) -> Result<Planned, Box<Diagnostic>> {
        let path = |tag: &ParsedTag| -> Vec<String> {
            let inner = self.tree.containing(tag.range.start).unwrap_or(p);
            let chain = self.tree.chain(inner);
            let from = chain.iter().position(|&e| e == p).map_or(0, |i| i + 1);
            chain[from..]
                .iter()
                .map(|&e| self.tree.name(e).to_string())
                .collect()
        };
        let reference = path(block.open);
        for tag in block.elses.iter().chain([&block.close]) {
            let other = path(tag);
            if other != reference {
                return Err(self.error(
                    tag,
                    format!(
                        "{} and {} sit in different parts of the paragraph ({} vs {}); keep them both inside or both outside the hyperlink/field",
                        block.open.text,
                        tag.text,
                        reference.join("/"),
                        other.join("/")
                    ),
                ));
            }
        }
        let cuts: Vec<Range<usize>> = block.elses.iter().map(|t| t.range.clone()).collect();
        let range = block.open.range.end..block.close.range.start;
        let branches = split(&range, &cuts);
        let extent = Extent {
            scope: Scope::Inline,
            range,
            branches,
        };
        let merge = self.merge(block, &extent, &[])?;
        Ok(self.planned(block, extent, merge))
    }

    /// Block spanning sibling units `uo..=uc` (paragraphs, rows, content controls).
    fn units(
        &self,
        block: &Block,
        scope: Scope,
        uo: usize,
        uc: usize,
        skips: &mut Vec<Event>,
    ) -> Result<Extent, Box<Diagnostic>> {
        let elements = &self.tree.elements;
        let distinct = uo != uc;
        // A marker paragraph that carries a section break stays, outside
        // the block, so hiding or repeating the block keeps exactly one
        // break; only a section block takes its closing one in.
        let keeps_break =
            |u: usize| self.ends_section(u) && self.control_only(&elements[u].range());
        let start = if distinct && self.unit_removable(uo) {
            skips.push(Event::Skip(elements[uo].range()));
            elements[uo].end
        } else if distinct && keeps_break(uo) {
            elements[uo].end
        } else {
            elements[uo].start
        };
        let end = if distinct && self.unit_removable(uc) {
            skips.push(Event::Skip(elements[uc].range()));
            elements[uc].start
        } else if distinct && scope != Scope::Section && keeps_break(uc) {
            elements[uc].start
        } else {
            elements[uc].end
        };
        let unit_name = if scope == Scope::Row {
            "row"
        } else {
            "paragraph"
        };
        let parent = elements[uo].parent;
        let mut cuts = Vec::new();
        for tag in &block.elses {
            let p = self.paragraph_of(tag);
            let chain = self.tree.chain(p);
            let unit = chain
                .iter()
                .copied()
                .find(|&e| elements[e].parent == parent && e != uo && e != uc);
            match unit {
                Some(u)
                    if elements[u].start >= start
                        && elements[u].end <= end
                        && self.unit_removable(u) =>
                {
                    skips.push(Event::Skip(elements[u].range()));
                    cuts.push(elements[u].range());
                }
                _ => {
                    return Err(self.error(
                        tag,
                        format!(
                            "{} must be alone in its own {unit_name} between {} and {}",
                            tag.text, block.open.text, block.close.text
                        ),
                    ));
                }
            }
        }
        let range = start..end.max(start);
        let branches = split(&range, &cuts);
        Ok(Extent {
            scope,
            range,
            branches,
        })
    }
}

/// Splits `range` into branches around sorted `cuts`.
fn split(range: &Range<usize>, cuts: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut branches = Vec::with_capacity(cuts.len() + 1);
    let mut from = range.start;
    for cut in cuts {
        branches.push(from..cut.start);
        from = cut.end;
    }
    branches.push(from..range.end);
    branches
}
