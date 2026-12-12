//! Writing a value inside a `<w:t>`: NFC, XML escaping, line breaks and tabs.

use unicode_normalization::UnicodeNormalization;

const BREAK: &str = r#"</w:t><w:br/><w:t xml:space="preserve">"#;
const TAB: &str = r#"</w:t><w:tab/><w:t xml:space="preserve">"#;

/// Characters XML 1.0 does not allow (C0 controls other than tab/newline, U+FFFE/F).
fn allowed(c: char) -> bool {
    !(c < ' ' && c != '\n' && c != '\t' || c == '\u{FFFE}' || c == '\u{FFFF}')
}

pub(super) fn write_text(out: &mut Vec<u8>, text: &str) {
    let mut buffer = String::with_capacity(text.len());
    for c in text.nfc().filter(|&c| allowed(c)) {
        match c {
            '&' => buffer.push_str("&amp;"),
            '<' => buffer.push_str("&lt;"),
            '>' => buffer.push_str("&gt;"),
            '\n' => buffer.push_str(BREAK),
            '\t' => buffer.push_str(TAB),
            c => buffer.push(c),
        }
    }
    out.extend_from_slice(buffer.as_bytes());
}
