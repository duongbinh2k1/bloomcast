//! Tag syntax (compile step 3, `docs/04-template-syntax.md`): parsing each tag
//! into an AST and checking the block structure of a part.

mod ast;
pub(crate) mod blocks;
mod lexer;
mod parser;

use std::fmt;
use std::ops::Range;

pub use ast::{
    Aggregate, ArithOp, BlockKind, CompareOp, Expr, Filter, Literal, Path, PathRoot, Segment, Tag,
    TagOption,
};
pub use blocks::MAX_BLOCK_DEPTH;
pub use parser::parse_tag;

use crate::normalize::{Delimiters, NormalizedPart, SpanKind};
use crate::{Diagnostic, Location};

pub use crate::format::BUILTIN_FORMATTERS;

/// A syntax error inside one tag. `column` is 1-based, counted in chars of the tag content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub message: String,
    pub column: usize,
}

impl SyntaxError {
    pub(crate) fn new(message: impl Into<String>, index: usize) -> Self {
        Self {
            message: message.into(),
            column: index + 1,
        }
    }
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (column {})", self.message, self.column)
    }
}

impl std::error::Error for SyntaxError {}

/// A valid tag of a part.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedTag {
    pub tag: Tag,
    /// Source text, delimiters included.
    pub text: String,
    /// Byte range in the normalized part XML.
    pub range: Range<usize>,
    pub location: Location,
}

/// Tags of a part in document order, plus E001–E004/E007 diagnostics.
/// Invalid tags are reported and left out of `tags`.
#[derive(Debug, Clone)]
pub struct ParsedPart {
    pub part: String,
    pub tags: Vec<ParsedTag>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses every tag of a normalized part. `formatters` lists the formatter names
/// that exist (built-in plus those registered by the host).
pub fn parse_part(
    part: &NormalizedPart,
    delimiters: &Delimiters,
    formatters: &[&str],
) -> ParsedPart {
    let mut tags = Vec::new();
    let mut diagnostics = Vec::new();
    for span in part.spans.iter().filter(|s| s.kind != SpanKind::Escape) {
        let inner = span
            .text
            .strip_prefix(delimiters.open())
            .and_then(|t| t.strip_suffix(delimiters.close()))
            .unwrap_or(&span.text);
        match parse_tag(inner) {
            Ok(tag) if span.kind == SpanKind::AltText && !matches!(tag, Tag::Image { .. }) => {
                diagnostics.push(Diagnostic {
                    code: "E001",
                    message: format!(
                        "Invalid tag {}: only image tags ({{{{%…}}}}) can go in a picture's alt text",
                        span.text
                    ),
                    location: span.location.clone(),
                });
            }
            Ok(tag) => {
                diagnostics.extend(unknown_formatters(
                    &tag,
                    &span.text,
                    &span.location,
                    formatters,
                ));
                tags.push(ParsedTag {
                    tag,
                    text: span.text.clone(),
                    range: span.range.clone(),
                    location: span.location.clone(),
                });
            }
            Err(err) => diagnostics.push(Diagnostic {
                code: "E001",
                message: format!("Invalid tag {}: {err}", span.text),
                location: span.location.clone(),
            }),
        }
    }
    diagnostics.extend(blocks::check(&tags, delimiters.open(), delimiters.close()));
    ParsedPart {
        part: part.part.clone(),
        tags,
        diagnostics,
    }
}

pub(crate) fn unknown_formatters(
    tag: &Tag,
    text: &str,
    location: &Location,
    known: &[&str],
) -> Vec<Diagnostic> {
    let Tag::Output { filters, .. } = tag else {
        return Vec::new();
    };
    filters
        .iter()
        .filter(|f| !known.contains(&f.name.as_str()))
        .map(|f| Diagnostic {
            code: "E004",
            message: format!(
                "Unknown formatter \"{}\" in {text} (available: {})",
                f.name,
                known.join(", ")
            ),
            location: location.clone(),
        })
        .collect()
}
