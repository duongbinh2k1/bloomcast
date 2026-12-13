//! Intermediate representation (compile steps 4–5, `docs/05-rendering-engine.md`):
//! static XML byte segments interleaved with dynamic nodes, with each block's
//! scope (inline, paragraph, row, table) already resolved.

mod assemble;
mod rich;
mod scope;
pub(crate) mod tree;

use std::fmt::Write as _;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::image::Sample;
use crate::normalize::{NormalizedPart, SpanKind};
use crate::syntax::{Expr, Filter, ParsedPart, Path, Tag, TagOption};

/// The unit a block repeats or shows/hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Inline,
    Paragraph,
    Row,
    Table,
    /// Paragraphs and tables whose last paragraph ends a section.
    Section,
    /// A whole presentation slide, repeated or removed.
    Slide,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Paragraph => "paragraph",
            Self::Row => "row",
            Self::Table => "table",
            Self::Section => "section",
            Self::Slide => "slide",
        }
    }
}

/// `merge="field"` on a loop over table rows: in consecutive copies whose
/// `key` has the same value (not null), the cells at `cells` (indices of
/// the row's `w:tc`) become one vertically merged cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Merge {
    pub key: Expr,
    pub cells: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub cond: Expr,
    pub body: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Node {
    /// XML copied to the output as is.
    Static(Vec<u8>),
    /// A value written inside a `<w:t>` (XML-escaped at render time).
    Output { expr: Expr, filters: Vec<Filter> },
    Each {
        list: Expr,
        item: Option<String>,
        index: Option<String>,
        scope: Scope,
        body: Vec<Node>,
        /// Rendered when the list is empty (`{{else}}` in `#each`).
        empty: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        merge: Option<Box<Merge>>,
    },
    /// `#if`/`else if`/`else`; `#unless x` is `#if (not x)`.
    If {
        scope: Scope,
        branches: Vec<Branch>,
        otherwise: Vec<Node>,
    },
    Image {
        path: Path,
        options: Vec<TagOption>,
        /// The sample picture whose alt text held the tag; `None` for a tag in text.
        sample: Option<Sample>,
        /// A QR code or barcode drawn from the value's text, not image data.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<crate::image::CodeKind>,
    },
    /// `{{~path}}`: HTML shown as formatted text.
    RichText {
        path: Path,
        /// Content of the tag run's `w:rPr`.
        run: Vec<u8>,
        /// Content of the paragraph's `w:pPr` when the tag is alone in its
        /// paragraph: the node then stands for the whole paragraph.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paragraph: Option<Vec<u8>>,
        /// Whether hyperlinks may be added (not inside a link or field).
        links: bool,
        /// Width available where the tag stands, in twips (the table cell's
        /// or the page's text width), for tables in the HTML; 0 if unknown.
        #[serde(default)]
        width: u32,
    },
}

/// Raw material for assembling the IR, in byte coordinates of the normalized XML.
#[derive(Debug, Clone)]
pub(crate) enum Event {
    /// Drop these bytes (control tags, marker paragraphs/rows).
    Skip(Range<usize>),
    /// Replace these bytes (e.g. add `xml:space="preserve"`).
    Patch(Range<usize>, Vec<u8>),
    /// Replace these bytes with a dynamic node.
    Leaf(Range<usize>, Node),
}

/// `{{pagebreak}}` inside a `<w:t>`.
const PAGE_BREAK: &[u8] = br#"</w:t><w:br w:type="page"/><w:t xml:space="preserve">"#;

/// Builds the IR of one normalized, parsed part. Returns E005 diagnostics when
/// a block's tags cannot be turned into a valid scope.
pub fn build_part(
    normalized: &NormalizedPart,
    parsed: &ParsedPart,
) -> Result<Vec<Node>, Vec<Diagnostic>> {
    let xml = normalized.xml.as_slice();
    let tree = tree::scan(&normalized.part, xml).map_err(|err| {
        vec![Diagnostic {
            code: err.code(),
            message: err.to_string(),
            location: crate::Location {
                part: normalized.part.clone(),
                paragraph: 0,
                table: None,
                snippet: String::new(),
            },
        }]
    })?;
    let resolver = scope::Resolver::new(xml, &tree, &parsed.tags);
    let (blocks, mut events) = resolver.blocks()?;
    events.extend(resolver.paragraph_skips());
    let mut errors = Vec::new();
    let tag_ranges: Vec<Range<usize>> = parsed.tags.iter().map(|t| t.range.clone()).collect();
    // Paragraphs a rich-text tag replaces as a whole.
    let mut replaced: Vec<Range<usize>> = Vec::new();
    for tag in &parsed.tags {
        let range = tag.range.clone();
        let alt_text = normalized
            .spans
            .iter()
            .any(|s| s.kind == SpanKind::AltText && s.range == range);
        let sample = if alt_text {
            match Sample::read(&xml[range.clone()], &tag.text) {
                Ok(sample) => Some(sample),
                Err(message) => {
                    errors.push(Diagnostic {
                        code: "E001",
                        message: format!("Invalid tag {}: {message}", tag.text),
                        location: tag.location.clone(),
                    });
                    continue;
                }
            }
        } else {
            None
        };
        events.push(match &tag.tag {
            Tag::Output { expr, filters } => Event::Leaf(
                range,
                Node::Output {
                    expr: expr.clone(),
                    filters: filters.clone(),
                },
            ),
            Tag::Image {
                path,
                options,
                code,
            } => Event::Leaf(
                range,
                Node::Image {
                    path: path.clone(),
                    options: options.clone(),
                    sample,
                    code: *code,
                },
            ),
            Tag::RichText(path) => {
                let (at, node) = rich::node(xml, &tree, path, &tag.text, &range, &tag_ranges);
                if at != range {
                    replaced.push(at.clone());
                }
                Event::Leaf(at, node)
            }
            // Ends the tag's `<w:t>`, breaks the page in the same run, and
            // reopens it for the text after the tag.
            Tag::PageBreak => Event::Leaf(range, Node::Static(PAGE_BREAK.to_vec())),
            // Sub-templates in the body are inserted before IR is built;
            // one left here is in a header, footer or note.
            Tag::Partial(_) => {
                errors.push(Diagnostic {
                    code: "E012",
                    message: format!(
                        "{}: sub-templates work only in the document body, not in headers, footers or notes",
                        tag.text
                    ),
                    location: tag.location.clone(),
                });
                continue;
            }
            _ => Event::Skip(range),
        });
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    for span in normalized
        .spans
        .iter()
        .filter(|s| s.kind == SpanKind::Escape)
    {
        events.push(Event::Skip(span.range.start..span.range.start + 1)); // the backslash
    }
    let preserve = !crate::normalize::drawingml(&normalized.part);
    if preserve {
        events.extend(preserve_patches(
            xml,
            &tree,
            &normalized
                .spans
                .iter()
                .map(|s| s.range.clone())
                .collect::<Vec<_>>(),
        ));
    }
    if !replaced.is_empty() {
        // What was inside a replaced paragraph goes with it.
        events.retain(|event| {
            let r = match event {
                Event::Skip(r) | Event::Patch(r, _) | Event::Leaf(r, _) => r,
            };
            !replaced
                .iter()
                .any(|p| p != r && p.start <= r.start && r.end <= p.end)
        });
    }
    assemble::assemble(xml, events, blocks)
}

/// `xml:space="preserve"` on every `<w:t>` holding a tag: values and removed
/// tags change the text, and Word trims edge spaces without it.
fn preserve_patches(xml: &[u8], tree: &tree::Tree, spans: &[Range<usize>]) -> Vec<Event> {
    tree.texts
        .iter()
        .filter(|(_, content)| {
            spans
                .iter()
                .any(|s| content.start <= s.start && s.end <= content.end)
        })
        .filter_map(|&(t, _)| {
            let element = &tree.elements[t];
            let tag = &xml[element.start..element.open_end];
            if tag.windows(9).any(|w| w == b"xml:space") {
                return None;
            }
            let body = tag.strip_suffix(b">")?;
            Some(Event::Patch(
                element.start..element.open_end,
                [body, b" xml:space=\"preserve\">"].concat(),
            ))
        })
        .collect()
}

/// Human-readable dump of an IR, for tests and debugging.
pub fn dump(nodes: &[Node]) -> String {
    let mut out = String::new();
    dump_into(&mut out, nodes, 0);
    out
}

fn dump_into(out: &mut String, nodes: &[Node], depth: usize) {
    let pad = "  ".repeat(depth);
    for node in nodes {
        match node {
            Node::Static(bytes) => {
                let _ = writeln!(out, "{pad}S {:?}", String::from_utf8_lossy(bytes));
            }
            Node::Output { expr, filters } => {
                let _ = writeln!(
                    out,
                    "{pad}= {}",
                    Tag::Output {
                        expr: expr.clone(),
                        filters: filters.clone()
                    }
                );
            }
            Node::Image {
                path,
                options,
                sample,
                code,
            } => {
                let tag = Tag::Image {
                    path: path.clone(),
                    options: options.clone(),
                    code: *code,
                };
                let place = if sample.is_some() { " (alt text)" } else { "" };
                let _ = writeln!(out, "{pad}{tag}{place}");
            }
            Node::RichText {
                path, paragraph, ..
            } => {
                let place = if paragraph.is_some() {
                    " (paragraph)"
                } else {
                    ""
                };
                let _ = writeln!(out, "{pad}~{path}{place}");
            }
            Node::Each {
                list,
                item,
                index,
                scope,
                body,
                empty,
                merge,
            } => {
                let alias = match (item, index) {
                    (Some(i), Some(n)) => format!(" as |{i} {n}|"),
                    (Some(i), None) => format!(" as |{i}|"),
                    _ => String::new(),
                };
                let merge = merge
                    .as_ref()
                    .map(|m| format!(" merge {} cells {:?}", m.key, m.cells))
                    .unwrap_or_default();
                let _ = writeln!(out, "{pad}#each {list}{alias} [{}]{merge}", scope.name());
                dump_into(out, body, depth + 1);
                if !empty.is_empty() {
                    let _ = writeln!(out, "{pad}else");
                    dump_into(out, empty, depth + 1);
                }
                let _ = writeln!(out, "{pad}/each");
            }
            Node::If {
                scope,
                branches,
                otherwise,
            } => {
                for (i, branch) in branches.iter().enumerate() {
                    let _ = if i == 0 {
                        writeln!(out, "{pad}#if {} [{}]", branch.cond, scope.name())
                    } else {
                        writeln!(out, "{pad}elif {}", branch.cond)
                    };
                    dump_into(out, &branch.body, depth + 1);
                }
                if !otherwise.is_empty() {
                    let _ = writeln!(out, "{pad}else");
                    dump_into(out, otherwise, depth + 1);
                }
                let _ = writeln!(out, "{pad}/if");
            }
        }
    }
}
