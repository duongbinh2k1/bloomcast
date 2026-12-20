//! Text functions beyond the common ones: searching, replacing, character
//! codes, and links.

use super::args::{Call, number, ok};
use super::*;

/// Windows-1252 characters 128–159 (`CHAR` and `CODE` use the ANSI code
/// page of Excel for Windows in the West); `None` where it has none.
const CP1252_HIGH: [Option<char>; 32] = [
    Some('€'),
    None,
    Some('‚'),
    Some('ƒ'),
    Some('„'),
    Some('…'),
    Some('†'),
    Some('‡'),
    Some('ˆ'),
    Some('‰'),
    Some('Š'),
    Some('‹'),
    Some('Œ'),
    None,
    Some('Ž'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('•'),
    Some('–'),
    Some('—'),
    Some('˜'),
    Some('™'),
    Some('š'),
    Some('›'),
    Some('œ'),
    None,
    Some('ž'),
    Some('Ÿ'),
];

fn ansi_char(code: u32) -> Option<char> {
    match code {
        128..=159 => CP1252_HIGH[(code - 128) as usize],
        1..=255 => char::from_u32(code),
        _ => None,
    }
}

fn ansi_code(c: char) -> u32 {
    match u32::from(c) {
        n @ (1..=127 | 160..=255) => n,
        _ => CP1252_HIGH
            .iter()
            .position(|h| *h == Some(c))
            .map_or(u32::from('?'), |i| 128 + i as u32),
    }
}

/// 1-based character position of `needle` in `hay` from `start`, with
/// `SEARCH`'s wildcards when `wild`.
fn position(needle: &str, hay: &str, start: f64, wild: bool) -> Value {
    let hay: Vec<char> = hay.chars().collect();
    if !(1.0..=hay.len() as f64 + 1.0).contains(&start) {
        return Value::Error("#VALUE!");
    }
    let from = start as usize - 1;
    let needle_chars: Vec<char> = needle.chars().collect();
    let found = (from..=hay.len()).find(|&i| {
        if wild {
            let rest: String = hay[i..].iter().collect();
            wildcard(&format!("{needle}*"), &rest)
        } else {
            hay[i..].starts_with(&needle_chars)
        }
    });
    found.map_or(Value::Error("#VALUE!"), |i| Value::Number(i as f64 + 1.0))
}

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    Ok(Some(match c.name {
        "CHAR" => {
            c.count(1..=1)?;
            let n = ok!(c.num(0)?).trunc();
            match ansi_char(n as u32).filter(|_| (1.0..=255.0).contains(&n)) {
                Some(ch) => Value::Text(ch.to_string()),
                None => Value::Error("#VALUE!"),
            }
        }
        "CODE" | "UNICODE" => {
            c.count(1..=1)?;
            let s = ok!(c.text(0)?);
            match s.chars().next() {
                None => Value::Error("#VALUE!"),
                Some(ch) if c.name == "CODE" => Value::Number(f64::from(ansi_code(ch))),
                Some(ch) => Value::Number(f64::from(u32::from(ch))),
            }
        }
        "UNICHAR" => {
            c.count(1..=1)?;
            let n = ok!(c.num(0)?).trunc();
            match char::from_u32(n as u32).filter(|_| n >= 1.0) {
                Some(ch) => Value::Text(ch.to_string()),
                None => Value::Error("#VALUE!"),
            }
        }
        "CLEAN" => {
            c.count(1..=1)?;
            Value::Text(
                ok!(c.text(0)?)
                    .chars()
                    .filter(|ch| u32::from(*ch) >= 32)
                    .collect(),
            )
        }
        "EXACT" => {
            c.count(2..=2)?;
            Value::Bool(ok!(c.text(0)?) == ok!(c.text(1)?))
        }
        "FIND" | "SEARCH" => {
            c.count(2..=3)?;
            let needle = ok!(c.text(0)?);
            let hay = ok!(c.text(1)?);
            let start = ok!(c.num_or(2, 1.0)?).trunc();
            if c.name == "FIND" {
                position(&needle, &hay, start, false)
            } else {
                position(&needle.to_lowercase(), &hay.to_lowercase(), start, true)
            }
        }
        "REPLACE" => {
            c.count(4..=4)?;
            let old: Vec<char> = ok!(c.text(0)?).chars().collect();
            let (start, n) = (ok!(c.num(1)?).trunc(), ok!(c.num(2)?).trunc());
            let new = ok!(c.text(3)?);
            if !(start >= 1.0 && n >= 0.0) {
                return Ok(Some(Value::Error("#VALUE!")));
            }
            let from = (start as usize - 1).min(old.len());
            let to = from.saturating_add(n as usize).min(old.len());
            let mut out: String = old[..from].iter().collect();
            out.push_str(&new);
            out.extend(&old[to..]);
            Value::Text(out)
        }
        "SUBSTITUTE" => {
            c.count(3..=4)?;
            let text = ok!(c.text(0)?);
            let old = ok!(c.text(1)?);
            let new = ok!(c.text(2)?);
            if old.is_empty() {
                return Ok(Some(Value::Text(text)));
            }
            if c.missing(3) {
                Value::Text(text.replace(&old, &new))
            } else {
                let nth = ok!(c.num(3)?).trunc();
                if nth < 1.0 {
                    return Ok(Some(Value::Error("#VALUE!")));
                }
                match text.match_indices(&old).nth(nth as usize - 1) {
                    Some((i, _)) => {
                        Value::Text(format!("{}{new}{}", &text[..i], &text[i + old.len()..]))
                    }
                    None => Value::Text(text),
                }
            }
        }
        "T" => {
            c.count(1..=1)?;
            match c.scalar(0)? {
                Value::Text(s) => Value::Text(s),
                Value::Error(e) => Value::Error(e),
                _ => Value::Text(String::new()),
            }
        }
        "ISNONTEXT" => {
            c.count(1..=1)?;
            Value::Bool(!matches!(c.scalar(0)?, Value::Text(_)))
        }
        "ISREF" => {
            c.count(1..=1)?;
            let reference = is_reference(&c.args[0]) && matches!(c.target(0)?, Target::Area(_));
            Value::Bool(reference)
        }
        "HYPERLINK" => {
            c.count(1..=2)?;
            let shown = if c.missing(1) { 0 } else { 1 };
            c.scalar(shown)?
        }
        "LENB" => {
            c.count(1..=1)?;
            number(ok!(c.text(0)?).chars().count() as f64)
        }
        _ => return Ok(None),
    }))
}
