//! Run normalization (compile step 2, `docs/05-rendering-engine.md`).
//!
//! Word often splits `{{customer_name}}` over several `<w:r>` (spell-check, edit
//! history, bookmarks). Normalization merges each tag into the run where it starts,
//! keeping that run's formatting, and reports where every tag ended up. Everything
//! that holds no split tag stays byte-identical.

mod alt_text;
mod plan;
mod rpr;
mod scan;
mod spans;
mod text;

use std::ops::Range;

use bloomcast_ooxml::{Package, TargetMode};

use crate::{CoreError, Diagnostic, Location};
use plan::{Edit, PendingSpan};

/// Tag delimiters. Default `{{` / `}}` (`docs/04-template-syntax.md` §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delimiters {
    open: String,
    close: String,
}

impl Default for Delimiters {
    fn default() -> Self {
        Self {
            open: "{{".into(),
            close: "}}".into(),
        }
    }
}

impl Delimiters {
    pub fn new(open: &str, close: &str) -> Result<Self, CoreError> {
        let bad = |why: &str| {
            Err(CoreError::InvalidOption(format!(
                "delimiters {open:?} {close:?}: {why}"
            )))
        };
        if open.is_empty() || close.is_empty() {
            return bad("must not be empty");
        }
        if open == close {
            return bad("opening and closing delimiters must differ");
        }
        if open.contains(['\\', '"', '\0'])
            || close.contains(['\\', '"', '\0'])
            || open.contains(char::is_whitespace)
            || close.contains(char::is_whitespace)
        {
            return bad("must not contain whitespace, quotes or backslashes");
        }
        Ok(Self {
            open: open.into(),
            close: close.into(),
        })
    }

    pub fn open(&self) -> &str {
        &self.open
    }

    pub fn close(&self) -> &str {
        &self.close
    }

    fn open_chars(&self) -> Vec<char> {
        self.open.chars().collect()
    }

    fn close_chars(&self) -> Vec<char> {
        self.close.chars().collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    /// `{{ … }}`, delimiters included.
    Tag,
    /// `\{{`: prints the opening delimiter literally (the backslash must be dropped).
    Escape,
    /// An image tag in a picture's alt text; the range covers the `<w:drawing>`.
    AltText,
}

/// A tag or escape, now entirely inside one `<w:t>` of the normalized XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    /// Decoded text, delimiters included.
    pub text: String,
    /// Byte range of the (XML-escaped) text in [`NormalizedPart::xml`].
    pub range: Range<usize>,
    pub location: Location,
}

/// Result of normalizing one part.
#[derive(Debug, Clone)]
pub struct NormalizedPart {
    pub part: String,
    pub xml: Vec<u8>,
    /// Tags and escapes in document order.
    pub spans: Vec<Span>,
    /// E001/E009 errors (the tag is left as is) and W103 warnings.
    pub diagnostics: Vec<Diagnostic>,
}

/// Normalizes one WordprocessingML part (document, header, footer…).
pub fn normalize_part(
    part: &str,
    xml: &[u8],
    delimiters: &Delimiters,
) -> Result<NormalizedPart, CoreError> {
    let mut edits = Vec::new();
    let mut pending = Vec::new();
    let mut diagnostics = Vec::new();
    for paragraph in scan::paragraphs(part, xml)? {
        let planned = plan::plan(part, xml, &paragraph, delimiters)?;
        edits.extend(planned.edits);
        pending.extend(planned.spans);
        diagnostics.extend(planned.diagnostics);
    }
    edits.sort_by_key(|e| e.range.start);
    let (output, shifts) = apply(xml, &edits)?;
    let mut spans: Vec<Span> = pending
        .into_iter()
        .map(|p| place(p, &edits, &shifts))
        .collect();
    let (alt_spans, alt_diagnostics) = alt_text::spans(part, &output, delimiters, &spans)?;
    spans.extend(alt_spans);
    diagnostics.extend(alt_diagnostics);
    spans.sort_by_key(|s| s.range.start);
    diagnostics.sort_by_key(|d| d.location.paragraph);
    Ok(NormalizedPart {
        part: part.to_string(),
        xml: output,
        spans,
        diagnostics,
    })
}

/// Normalizes the main document and its headers and footers.
pub fn normalize_package(
    package: &Package,
    delimiters: &Delimiters,
) -> Result<Vec<NormalizedPart>, CoreError> {
    template_parts(package)?
        .iter()
        .map(|name| {
            let xml = package.part(name).ok_or_else(|| {
                CoreError::Package(bloomcast_ooxml::PackageError::MissingPart(name.clone()))
            })?;
            normalize_part(name, xml, delimiters)
        })
        .collect()
}

/// Whether a part holds DrawingML text (presentation slides and notes:
/// `a:p`/`a:r`/`a:t`): `a:t` takes no `xml:space`, a line break is an
/// `a:br` between runs, and pictures are `p:pic`.
pub fn drawingml(part: &str) -> bool {
    part.starts_with("ppt/")
}

/// Parts that may contain tags: the main document, then its headers and footers.
pub fn template_parts(package: &Package) -> Result<Vec<String>, CoreError> {
    let main = package.main_document()?;
    if main.starts_with("ppt/") {
        return crate::slide::story_parts(package, &main);
    }
    let mut parts = vec![main.clone()];
    for rel in package.relationships_of(&main)? {
        let kind = rel.rel_type.rsplit('/').next().unwrap_or_default();
        let wanted = rel.mode == TargetMode::Internal && matches!(kind, "header" | "footer");
        if wanted && package.part(&rel.target).is_some() && !parts.contains(&rel.target) {
            parts.push(rel.target);
        }
    }
    Ok(parts)
}

/// Applies sorted, non-overlapping edits. Returns the output and, per edit,
/// the cumulative size change of all edits up to and including it.
fn apply(xml: &[u8], edits: &[Edit]) -> Result<(Vec<u8>, Vec<isize>), CoreError> {
    let mut output = Vec::with_capacity(xml.len());
    let mut shifts = Vec::with_capacity(edits.len());
    let (mut copied, mut shift) = (0usize, 0isize);
    for edit in edits {
        if edit.range.start < copied {
            return Err(CoreError::Internal(format!(
                "overlapping edits at byte {}",
                edit.range.start
            )));
        }
        output.extend_from_slice(&xml[copied..edit.range.start]);
        output.extend_from_slice(&edit.bytes);
        copied = edit.range.end;
        shift += edit.bytes.len() as isize - edit.range.len() as isize;
        shifts.push(shift);
    }
    output.extend_from_slice(&xml[copied..]);
    Ok((output, shifts))
}

/// Output position of source position `at` (not inside an edited range;
/// the start of an edited range maps to the start of its replacement).
fn map(at: usize, edits: &[Edit], shifts: &[isize]) -> usize {
    let before = edits.partition_point(|e| e.range.end <= at);
    let shift = if before == 0 { 0 } else { shifts[before - 1] };
    at.saturating_add_signed(shift)
}

fn place(pending: PendingSpan, edits: &[Edit], shifts: &[isize]) -> Span {
    let start = map(pending.content_start, edits, shifts);
    Span {
        kind: pending.kind,
        text: pending.text,
        range: start + pending.raw.start..start + pending.raw.end,
        location: pending.location,
    }
}
