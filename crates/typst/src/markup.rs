//! Typst markup helpers shared by every generator (documents, workbooks,
//! slides, charts): lengths, string literals, font families and colours.
//!
//! Text from a package is untrusted: whatever it holds must stay inside the
//! literal it is written to, so quotes and backslashes are escaped and
//! control characters dropped.

use crate::drawingml::Rgb;

/// A length in points, rounded to a hundredth (see `round_pt`), whole
/// numbers without a decimal point.
pub(crate) fn pt(value: f64) -> String {
    let rounded = round_pt(value);
    if rounded == rounded.trunc() {
        format!("{}pt", rounded as i64)
    } else {
        format!("{rounded}pt")
    }
}

/// A length as `pt` writes it: to a hundredth of a point.
pub(crate) fn round_pt(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// A Typst string literal; line breaks and other control characters are
/// dropped.
pub(crate) fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    push_escaped(&mut out, text, None);
    out.push('"');
    out
}

/// A Typst string literal on one line: line breaks become spaces, other
/// control characters are dropped.
pub(crate) fn string_on_one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    push_escaped(&mut out, text, Some(' '));
    out.push('"');
    out
}

/// Text as Typst markup: a string literal (`#"…"`) per line, the lines
/// joined by `#linebreak()`; an empty line writes no literal.
pub(crate) fn text_with_line_breaks(text: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("#linebreak()");
        }
        if line.is_empty() {
            continue;
        }
        out.push_str("#\"");
        push_escaped(&mut out, line, None);
        out.push('"');
    }
    out
}

/// A font family as a string literal. Quotes are left out of the name
/// rather than escaped, as no font family has one.
pub(crate) fn family(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push('"');
    for c in name.chars() {
        match c {
            '"' => {}
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// An opaque colour: `rgb("#rrggbb")`.
pub(crate) fn rgb(colour: Rgb) -> String {
    format!("rgb(\"{}\")", colour.hex())
}

/// A colour with its opacity (0–1): `rgb("#rrggbbaa")`.
pub(crate) fn rgb_alpha(colour: Rgb, alpha: f64) -> String {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("rgb(\"{}{a:02x}\")", colour.hex())
}

/// A colour given as six hex digits (`RRGGBB`, as WordprocessingML writes
/// it, kept in its case): `rgb("#RRGGBB")`.
pub(crate) fn rgb_hex(hex: &str) -> String {
    format!("rgb(\"#{hex}\")")
}

/// Escapes `text` into a string literal being written: `\` and `"` are
/// escaped; `\n` and `\r` become `newline` (or are dropped with `None`),
/// other control characters are dropped.
fn push_escaped(out: &mut String, text: &str, newline: Option<char>) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' => {
                if let Some(n) = newline {
                    out.push(n);
                }
            }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_rounded_to_a_hundredth() {
        assert_eq!(pt(12.0), "12pt");
        assert_eq!(pt(0.004), "0pt");
        assert_eq!(pt(1.256), "1.26pt");
        assert_eq!(pt(-3.5), "-3.5pt");
        assert_eq!(round_pt(1.234_9), 1.23);
    }

    #[test]
    fn strings_escape_quotes_and_backslashes() {
        assert_eq!(string(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(string("a\nb\r\tc"), "\"abc\"");
        assert_eq!(string(""), "\"\"");
    }

    #[test]
    fn one_line_strings_turn_line_breaks_into_spaces() {
        assert_eq!(string_on_one_line("a\nb\r\nc\u{7}"), "\"a b  c\"");
        assert_eq!(string_on_one_line("\\\""), r#""\\\"""#);
    }

    #[test]
    fn text_keeps_line_breaks_as_markup() {
        assert_eq!(text_with_line_breaks("a\nb"), "#\"a\"#linebreak()#\"b\"");
        assert_eq!(
            text_with_line_breaks("a\n\nb"),
            "#\"a\"#linebreak()#linebreak()#\"b\""
        );
        assert_eq!(text_with_line_breaks("x\r\n"), "#\"x\"#linebreak()");
        assert_eq!(text_with_line_breaks(""), "");
        assert_eq!(text_with_line_breaks("\"]#x\\"), r#"#"\"]#x\\""#);
    }

    #[test]
    fn families_leave_out_quotes_and_escape_backslashes() {
        assert_eq!(family("Times New Roman"), "\"Times New Roman\"");
        assert_eq!(family("A\"B"), "\"AB\"");
        // A trailing backslash cannot end the literal early.
        assert_eq!(family("Font\\"), "\"Font\\\\\"");
    }

    #[test]
    fn colours() {
        assert_eq!(rgb(Rgb(255, 0, 16)), "rgb(\"#ff0010\")");
        assert_eq!(rgb_alpha(Rgb(255, 0, 0), 0.5), "rgb(\"#ff000080\")");
        assert_eq!(rgb_alpha(Rgb(255, 0, 0), 2.0), "rgb(\"#ff0000ff\")");
        assert_eq!(rgb_hex("FF00AA"), "rgb(\"#FF00AA\")");
    }
}
