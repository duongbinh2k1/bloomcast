//! Planning the edits that merge each tag into the first run it starts in.

use std::ops::Range;

use super::scan::{Item, Paragraph, TextNode};
use super::spans::{self, BARRIER, Found};
use super::{Delimiters, SpanKind, rpr, text};
use crate::{CoreError, Diagnostic, Location};

/// Replace `range` of the source XML with `bytes`.
#[derive(Debug)]
pub(super) struct Edit {
    pub range: Range<usize>,
    pub bytes: Vec<u8>,
}

/// A span whose final byte range is known relative to its text node's content.
#[derive(Debug)]
pub(super) struct PendingSpan {
    pub kind: SpanKind,
    pub text: String,
    /// Source offset of the content of the `<w:t>` holding the span.
    pub content_start: usize,
    /// Byte range within that content, after normalization.
    pub raw: Range<usize>,
    pub location: Location,
}

#[derive(Debug, Default)]
pub(super) struct Planned {
    pub edits: Vec<Edit>,
    pub spans: Vec<PendingSpan>,
    pub diagnostics: Vec<Diagnostic>,
}

const SNIPPET_CONTEXT: usize = 20;
const SHORT_TAG: usize = 40;

/// Flat text of a paragraph: every char of its text nodes, barriers as [`BARRIER`].
struct Flat {
    chars: Vec<char>,
    /// Text item each char comes from (`None` for barriers).
    source: Vec<Option<usize>>,
    /// Decoded chars and raw offsets of each text item.
    decoded: Vec<Option<(Vec<char>, Vec<usize>)>>,
    /// Flat index where each item starts (one extra entry for the end).
    item_start: Vec<usize>,
}

fn flatten(part: &str, xml: &[u8], paragraph: &Paragraph) -> Result<Flat, CoreError> {
    let mut flat = Flat {
        chars: Vec::new(),
        source: Vec::new(),
        decoded: Vec::new(),
        item_start: Vec::new(),
    };
    for (index, item) in paragraph.items.iter().enumerate() {
        flat.item_start.push(flat.chars.len());
        match item {
            Item::Barrier => {
                flat.chars.push(BARRIER);
                flat.source.push(None);
                flat.decoded.push(None);
            }
            Item::Text(node) => {
                let (chars, offsets) = text::decode(&xml[node.content.clone()])
                    .map_err(|e| CoreError::xml(part, e))?;
                flat.chars.extend(&chars);
                flat.source
                    .extend(std::iter::repeat_n(Some(index), chars.len()));
                flat.decoded.push(Some((chars, offsets)));
            }
        }
    }
    flat.item_start.push(flat.chars.len());
    Ok(flat)
}

pub(super) fn plan(
    part: &str,
    xml: &[u8],
    paragraph: &Paragraph,
    delimiters: &Delimiters,
) -> Result<Planned, CoreError> {
    let flat = flatten(part, xml, paragraph)?;
    let found = spans::find(
        &flat.chars,
        &delimiters.open_chars(),
        &delimiters.close_chars(),
    );
    let mut planned = Planned::default();
    if found.is_empty() {
        return Ok(planned);
    }

    // Every char of a tag or escape moves to the text node where it starts.
    let mut owner = flat.source.clone();
    for (kind, range) in &found {
        if matches!(kind, Found::Tag | Found::Escape) {
            let first = flat.source[range.start];
            owner[range.clone()].iter_mut().for_each(|o| *o = first);
        }
    }
    let mut new_text: Vec<Vec<char>> = vec![Vec::new(); paragraph.items.len()];
    for (f, item) in owner.iter().enumerate() {
        if let Some(k) = item {
            new_text[*k].push(flat.chars[f]);
        }
    }
    let changed: Vec<bool> = (0..paragraph.items.len())
        .map(|k| {
            flat.decoded[k]
                .as_ref()
                .is_some_and(|(chars, _)| *chars != new_text[k])
        })
        .collect();

    let context = Context {
        part,
        paragraph,
        flat: &flat,
        delimiters,
    };
    let preserve = !super::drawingml(part);
    plan_edits(xml, paragraph, &new_text, &changed, preserve, &mut planned);
    for (kind, range) in found {
        match kind {
            Found::Unclosed | Found::Barrier => {
                planned.diagnostics.push(context.error(kind, range))
            }
            Found::Tag | Found::Escape => {
                let merged = flat.source[range.clone()]
                    .iter()
                    .any(|s| *s != flat.source[range.start]);
                if merged {
                    remove_proof_errors(paragraph, &flat, &range, &mut planned);
                }
                if kind == Found::Tag {
                    planned
                        .diagnostics
                        .extend(context.formatting_warning(xml, &range));
                }
                planned
                    .spans
                    .push(context.span(kind, range, &owner, &new_text, &changed));
            }
        }
    }
    Ok(planned)
}

/// Runs left with only emptied text are removed; other changed text nodes are rewritten.
fn plan_edits(
    xml: &[u8],
    paragraph: &Paragraph,
    new_text: &[Vec<char>],
    changed: &[bool],
    preserve: bool,
    planned: &mut Planned,
) {
    let nodes = || {
        paragraph
            .items
            .iter()
            .enumerate()
            .filter_map(|(k, item)| match item {
                Item::Text(node) => Some((k, node)),
                Item::Barrier => None,
            })
    };
    let dropped: Vec<bool> = paragraph
        .runs
        .iter()
        .enumerate()
        .map(|(r, run)| {
            let mut texts = nodes().filter(|(_, node)| node.run == r).peekable();
            let has_text = texts.peek().is_some();
            let (mut any_changed, mut all_empty) = (false, true);
            for (k, _) in texts {
                any_changed |= changed[k];
                all_empty &= new_text[k].is_empty();
            }
            has_text && any_changed && all_empty && !run.has_other
        })
        .collect();
    for (run, _) in paragraph.runs.iter().zip(&dropped).filter(|(_, d)| **d) {
        planned.edits.push(Edit {
            range: run.range.clone(),
            bytes: Vec::new(),
        });
    }
    for (k, node) in nodes().filter(|(k, node)| changed[*k] && !dropped[node.run]) {
        if preserve && !node.preserve && text::has_edge_whitespace(&new_text[k]) {
            planned.edits.push(Edit {
                range: node.start_tag.clone(),
                bytes: preserve_tag(xml, node),
            });
        }
        let (escaped, _) = text::escape(&new_text[k]);
        planned.edits.push(Edit {
            range: node.content.clone(),
            bytes: escaped.into_bytes(),
        });
    }
}

/// The node's start tag with `xml:space="preserve"` added before its final `>`.
fn preserve_tag(xml: &[u8], node: &TextNode) -> Vec<u8> {
    let tag = &xml[node.start_tag.clone()];
    let body = tag.strip_suffix(b">").unwrap_or(tag);
    [body, b" xml:space=\"preserve\">"].concat()
}

fn remove_proof_errors(
    paragraph: &Paragraph,
    flat: &Flat,
    span: &Range<usize>,
    planned: &mut Planned,
) {
    for (range, items_before) in &paragraph.proof_errors {
        let at = flat.item_start[*items_before];
        if span.start < at && at < span.end {
            planned.edits.push(Edit {
                range: range.clone(),
                bytes: Vec::new(),
            });
        }
    }
}

struct Context<'a> {
    part: &'a str,
    paragraph: &'a Paragraph,
    flat: &'a Flat,
    delimiters: &'a Delimiters,
}

impl Context<'_> {
    fn location(&self, range: &Range<usize>) -> Location {
        let start = range.start.saturating_sub(SNIPPET_CONTEXT);
        let end = (range.end + SNIPPET_CONTEXT).min(self.flat.chars.len());
        Location {
            part: self.part.to_string(),
            paragraph: self.paragraph.ordinal,
            table: self.paragraph.table,
            snippet: self.text(start..end),
        }
    }

    fn text(&self, range: Range<usize>) -> String {
        self.flat.chars[range]
            .iter()
            .map(|&c| if c == BARRIER { ' ' } else { c })
            .collect()
    }

    fn short(&self, range: &Range<usize>) -> String {
        let text = self.text(range.clone());
        match text.char_indices().nth(SHORT_TAG) {
            Some((cut, _)) => format!("{}…", &text[..cut]),
            None => text,
        }
    }

    fn error(&self, kind: Found, range: Range<usize>) -> Diagnostic {
        let tag = self.short(&range);
        let (code, message) = match kind {
            Found::Unclosed => (
                "E001",
                format!(
                    "Tag {tag} is not closed with {} in the same paragraph",
                    self.delimiters.close
                ),
            ),
            _ => (
                "E009",
                format!(
                    "Tag {tag} contains a tab, line break, image or field; a tag must be plain text"
                ),
            ),
        };
        Diagnostic {
            code,
            message,
            location: self.location(&range),
        }
    }

    /// W103 when the runs a tag spans do not look the same.
    fn formatting_warning(&self, xml: &[u8], range: &Range<usize>) -> Option<Diagnostic> {
        let mut runs: Vec<usize> = Vec::new();
        for k in self.flat.source[range.clone()].iter().flatten() {
            if let Item::Text(node) = &self.paragraph.items[*k]
                && runs.last() != Some(&node.run)
            {
                runs.push(node.run);
            }
        }
        let rpr_of = |r: usize| self.paragraph.runs[r].rpr.clone().map(|x| &xml[x]);
        let first = rpr_of(*runs.first()?);
        let other = runs[1..]
            .iter()
            .map(|&r| rpr_of(r))
            .find(|o| rpr::canonical(*o) != rpr::canonical(first))?;
        let show = |x: Option<&[u8]>| {
            x.map_or_else(
                || "(none)".to_string(),
                |b| String::from_utf8_lossy(b).into_owned(),
            )
        };
        Some(Diagnostic {
            code: "W103",
            message: format!(
                "Tag {} spans runs with different formatting; the output uses the first run's formatting. First run: {}; other run: {}",
                self.short(range),
                show(first),
                show(other)
            ),
            location: self.location(range),
        })
    }

    fn span(
        &self,
        kind: Found,
        range: Range<usize>,
        owner: &[Option<usize>],
        new_text: &[Vec<char>],
        changed: &[bool],
    ) -> PendingSpan {
        let holder = owner[range.start].unwrap_or_default();
        let at = owner[..range.start]
            .iter()
            .filter(|o| **o == Some(holder))
            .count();
        let len = range.len();
        let offsets = if changed[holder] {
            text::escape(&new_text[holder]).1
        } else {
            self.flat.decoded[holder]
                .as_ref()
                .map(|(_, o)| o.clone())
                .unwrap_or_default()
        };
        let content_start = match &self.paragraph.items[holder] {
            Item::Text(node) => node.content.start,
            Item::Barrier => 0,
        };
        PendingSpan {
            kind: if kind == Found::Escape {
                SpanKind::Escape
            } else {
                SpanKind::Tag
            },
            text: self.flat.chars[range.clone()].iter().collect(),
            content_start,
            raw: offsets[at]..offsets[at + len],
            location: self.location(&range),
        }
    }
}
