//! Decoding and escaping `<w:t>` content while keeping byte offsets.

/// Decodes raw XML text into chars, with the raw byte offset of each char
/// (plus one final entry: the raw length).
pub(super) fn decode(raw: &[u8]) -> Result<(Vec<char>, Vec<usize>), String> {
    let text = std::str::from_utf8(raw).map_err(|e| e.to_string())?;
    let mut chars = Vec::with_capacity(text.len());
    let mut offsets = Vec::with_capacity(text.len() + 1);
    let mut rest = text.char_indices();
    while let Some((at, ch)) = rest.next() {
        offsets.push(at);
        if ch != '&' {
            chars.push(ch);
            continue;
        }
        let end = text[at..]
            .find(';')
            .map(|i| at + i)
            .ok_or_else(|| format!("unterminated entity at byte {at}"))?;
        chars.push(entity(&text[at + 1..end])?);
        for _ in at + 1..=end {
            rest.next();
        }
    }
    offsets.push(raw.len());
    Ok((chars, offsets))
}

fn entity(name: &str) -> Result<char, String> {
    let code = match name {
        "amp" => return Ok('&'),
        "lt" => return Ok('<'),
        "gt" => return Ok('>'),
        "quot" => return Ok('"'),
        "apos" => return Ok('\''),
        _ => match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => name.strip_prefix('#').and_then(|dec| dec.parse().ok()),
        },
    };
    code.filter(|&c| c != 0)
        .and_then(char::from_u32)
        .ok_or_else(|| format!("unknown entity &{name};"))
}

/// Escapes chars for XML text content, returning the text and per-char offsets
/// (plus one final entry: the escaped length).
pub(super) fn escape(chars: &[char]) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(chars.len());
    let mut offsets = Vec::with_capacity(chars.len() + 1);
    for &ch in chars {
        offsets.push(out.len());
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    offsets.push(out.len());
    (out, offsets)
}

/// Whether Word would trim this text unless `xml:space="preserve"` is set.
pub(super) fn has_edge_whitespace(chars: &[char]) -> bool {
    let is_ws = |c: &char| matches!(c, ' ' | '\t' | '\n' | '\r');
    chars.first().is_some_and(is_ws) || chars.last().is_some_and(is_ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_entities_with_offsets() {
        let (chars, offsets) = decode("a&amp;b&#x1EA0;c&#65;".as_bytes()).unwrap();
        assert_eq!(chars.iter().collect::<String>(), "a&bẠcA");
        assert_eq!(offsets, [0, 1, 6, 7, 15, 16, 21]);
    }

    #[test]
    fn rejects_bad_entities() {
        assert!(decode(b"&bogus;").is_err());
        assert!(decode(b"&#0;").is_err());
        assert!(decode(b"a & b").is_err());
    }

    #[test]
    fn escape_round_trips() {
        let chars: Vec<char> = "x < y & z".chars().collect();
        let (text, offsets) = escape(&chars);
        assert_eq!(text, "x &lt; y &amp; z");
        assert_eq!(decode(text.as_bytes()).unwrap(), (chars, offsets));
    }
}
