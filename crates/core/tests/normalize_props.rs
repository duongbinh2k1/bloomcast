//! Property tests for run normalization.

use bloomcast_core::normalize::{Delimiters, normalize_part};
use proptest::prelude::*;

const HEAD: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p>"#;
const TAIL: &str = "</w:p></w:body></w:document>";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn paragraph(chunks: &[String]) -> String {
    let runs: String = chunks
        .iter()
        .map(|c| {
            format!(
                r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
                escape(c)
            )
        })
        .collect();
    format!("{HEAD}{runs}{TAIL}")
}

/// Visible text of the paragraph (all `<w:t>` contents, decoded).
fn visible_text(xml: &[u8]) -> String {
    let xml = std::str::from_utf8(xml).unwrap();
    let mut out = String::new();
    for piece in xml.split("<w:t").skip(1) {
        let content = &piece[piece.find('>').unwrap() + 1..];
        let content = &content[..content.find("</w:t>").unwrap_or(0)];
        out.push_str(
            &content
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&"),
        );
    }
    out
}

proptest! {
    #[test]
    fn text_without_tags_is_byte_identical(chunks in prop::collection::vec("[a-zA-Z0-9 &<>}\\\\.,]{0,12}", 1..8)) {
        let input = paragraph(&chunks);
        let part = normalize_part("p.xml", input.as_bytes(), &Delimiters::default()).unwrap();
        prop_assert_eq!(part.xml, input.into_bytes());
        prop_assert!(part.spans.is_empty());
    }

    #[test]
    fn merging_keeps_visible_text_and_puts_each_tag_in_one_text_node(
        words in prop::collection::vec("[a-z]{1,6}", 1..5),
        cuts in prop::collection::vec(0usize..40, 0..6),
    ) {
        let text: String = words.iter().map(|w| format!("x {{{{{w}}}}} ")).collect();
        let mut points: Vec<usize> = cuts.into_iter().map(|c| c % (text.len() + 1)).collect();
        points.sort_unstable();
        points.dedup();
        let mut chunks = Vec::new();
        let mut last = 0;
        for p in points.into_iter().chain([text.len()]) {
            chunks.push(text[last..p].to_string());
            last = p;
        }
        let input = paragraph(&chunks);
        let part = normalize_part("p.xml", input.as_bytes(), &Delimiters::default()).unwrap();
        prop_assert!(part.diagnostics.is_empty());
        prop_assert_eq!(visible_text(&part.xml), text);
        prop_assert_eq!(part.spans.len(), words.len());
        for (span, word) in part.spans.iter().zip(&words) {
            let wanted = format!("{{{{{word}}}}}");
            prop_assert_eq!(&span.text, &wanted);
            prop_assert_eq!(&part.xml[span.range.clone()], wanted.as_bytes());
        }
    }
}
