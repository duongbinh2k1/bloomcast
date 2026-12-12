//! Finding tags and escapes in the flat text of a paragraph.

use std::ops::Range;

/// Stands for non-text run content (tab, break, drawing, field char…) in the flat text.
pub(super) const BARRIER: char = '\0';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    Tag,
    Escape,
    /// `{{` without a closing delimiter in the paragraph (E001).
    Unclosed,
    /// A tag containing non-text content (E009).
    Barrier,
}

pub(super) fn find(text: &[char], open: &[char], close: &[char]) -> Vec<(Found, Range<usize>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i] == '\\' && text[i + 1..].starts_with(open) {
            let end = i + 1 + open.len();
            out.push((Found::Escape, i..end));
            i = end;
        } else if text[i..].starts_with(open) {
            let (kind, end) = tag_end(text, i, open.len(), close);
            out.push((kind, i..end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Finds where the tag opened at `start` ends. Closers inside string literals
/// (`"…"` or `“…”`) do not count.
fn tag_end(text: &[char], start: usize, open_len: usize, close: &[char]) -> (Found, usize) {
    let mut quote: Option<char> = None;
    let mut j = start + open_len;
    while j < text.len() {
        let c = text[j];
        if c == BARRIER {
            return match find_from(text, j, close) {
                Some(k) => (Found::Barrier, k + close.len()),
                None => (Found::Unclosed, text.len()),
            };
        }
        match quote {
            Some(end) if c == end => quote = None,
            Some(_) => {}
            None if c == '"' => quote = Some('"'),
            None if c == '“' => quote = Some('”'),
            None if text[j..].starts_with(close) => return (Found::Tag, j + close.len()),
            None => {}
        }
        j += 1;
    }
    (Found::Unclosed, text.len())
}

fn find_from(text: &[char], from: usize, needle: &[char]) -> Option<usize> {
    (from..text.len()).find(|&k| text[k..].starts_with(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<(Found, String)> {
        let chars: Vec<char> = text.chars().collect();
        find(&chars, &['{', '{'], &['}', '}'])
            .into_iter()
            .map(|(kind, r)| (kind, chars[r].iter().collect()))
            .collect()
    }

    #[test]
    fn finds_tags_escapes_and_errors() {
        assert_eq!(run("a {{x}} b"), [(Found::Tag, "{{x}}".into())]);
        assert_eq!(run(r"\{{x}}"), [(Found::Escape, r"\{{".into())]);
        assert_eq!(run("{{x"), [(Found::Unclosed, "{{x".into())]);
        assert_eq!(
            run("{{a\0b}} {{c}}"),
            [
                (Found::Barrier, "{{a\0b}}".into()),
                (Found::Tag, "{{c}}".into())
            ]
        );
        assert_eq!(run("{{a\0b"), [(Found::Unclosed, "{{a\0b".into())]);
        assert_eq!(
            run("{{x ?? “}}” }}"),
            [(Found::Tag, "{{x ?? “}}” }}".into())]
        );
        assert!(run("{ } }} {").is_empty());
    }
}
