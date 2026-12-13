//! Image tags in a picture's alt text (`descr` of `wp:docPr`): the picture is
//! a sample to swap. Each becomes a span covering the whole `<w:drawing>`.

use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::{Delimiters, Span, SpanKind};
use crate::{CoreError, Diagnostic, Location};

/// Alt-text spans of `xml` (already normalized). Pictures holding text tags
/// (e.g. a text box) cannot be swapped: E001.
pub(super) fn spans(
    part: &str,
    xml: &[u8],
    delimiters: &Delimiters,
    text_spans: &[Span],
) -> Result<(Vec<Span>, Vec<Diagnostic>), CoreError> {
    // A Word drawing names its alt text in `wp:docPr`; a slide picture in
    // its `p:nvPicPr/p:cNvPr`.
    let (container, holder) = if super::drawingml(part) {
        ("pic", "cNvPr")
    } else {
        ("drawing", "docPr")
    };
    let mut reader = Reader::from_reader(xml);
    // Open drawings: start offset and the alt-text tag found inside, if any.
    let mut drawings: Vec<(usize, Option<String>)> = Vec::new();
    let mut depth_names: Vec<String> = Vec::new();
    let mut paragraph = 0;
    let mut spans = Vec::new();
    let mut diagnostics = Vec::new();
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let event = reader.read_event().map_err(|e| CoreError::xml(part, e))?;
        let after = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let (element, empty) = match &event {
            Event::Start(e) => (Some(e), false),
            Event::Empty(e) => (Some(e), true),
            Event::End(_) => {
                if depth_names.pop().as_deref() == Some(container) {
                    let (start, tag) = drawings.pop().unwrap_or_default();
                    if let Some(text) = tag {
                        let location = Location {
                            part: part.to_string(),
                            paragraph,
                            table: None,
                            snippet: text.clone(),
                        };
                        let range: Range<usize> = start..after;
                        if text_spans.iter().any(|s| range.contains(&s.range.start)) {
                            diagnostics.push(Diagnostic {
                                code: "E001",
                                message: format!(
                                    "Invalid tag {text}: an image tag in alt text must be on a picture, not on a shape holding other tags"
                                ),
                                location,
                            });
                        } else {
                            spans.push(Span {
                                kind: SpanKind::AltText,
                                text,
                                range,
                                location,
                            });
                        }
                    }
                }
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        let Some(element) = element else { continue };
        let name = element.local_name().into_inner().to_string();
        match name.as_str() {
            "p" => paragraph += 1,
            n if n == container && !empty => drawings.push((before, None)),
            n if n == holder => {
                if let Some(drawing) = drawings.last_mut() {
                    drawing.1 = alt_text_tag(element, delimiters);
                }
            }
            _ => {}
        }
        if !empty {
            depth_names.push(name);
        }
    }
    Ok((spans, diagnostics))
}

/// The first `{{…}}` in the element's `descr`, decoded.
fn alt_text_tag(
    element: &quick_xml::events::BytesStart<'_>,
    delimiters: &Delimiters,
) -> Option<String> {
    let descr = element
        .attributes()
        .flatten()
        .find(|a| a.key.local_name().into_inner() == "descr")?;
    let text = descr
        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
        .ok()?;
    let start = text.find(delimiters.open())?;
    let len = text[start..].find(delimiters.close())? + delimiters.close().len();
    Some(text[start..start + len].to_string())
}
