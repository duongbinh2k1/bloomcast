//! Numbers through digit placeholders: General, fixed and scientific.

use super::Unsupported;
use super::parse::Token;

/// Excel's General format: up to ten significant digits, scientific for
/// very large or small values.
pub fn general(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".to_string();
    }
    let abs = value.abs();
    if !(1e-9..1e11).contains(&abs) {
        let text = format!("{value:.5E}");
        let (mantissa, exponent) = text.split_once('E').unwrap_or((&text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}E{sign}{:02}", exponent.abs());
    }
    let int_digits = if abs < 1.0 {
        1
    } else {
        abs.log10().floor() as i32 + 1
    };
    let decimals = (10 - int_digits).max(0) as usize;
    let text = rounded(value, decimals);
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// `value` with `decimals` digits, halves away from zero, decided on the
/// shortest decimal form of the value (as Excel does: 1.005 → 1.01).
fn rounded(value: f64, decimals: usize) -> String {
    // 15 significant digits strip binary noise before rounding.
    let exact: f64 = format!("{value:.14e}").parse().unwrap_or(value);
    let shown = format!("{}", exact.abs());
    let (int, frac) = shown.split_once('.').unwrap_or((&shown, ""));
    let mut digits: Vec<u8> = int.bytes().map(|b| b - b'0').collect();
    let mut kept: Vec<u8> = frac.bytes().take(decimals).map(|b| b - b'0').collect();
    kept.resize(decimals, 0);
    digits.extend(&kept);
    if frac.as_bytes().get(decimals).is_some_and(|&b| b >= b'5') {
        // Carry the rounding up through the digits.
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - decimals;
    let mut text: String = digits[..split]
        .iter()
        .map(|d| char::from(b'0' + d))
        .collect();
    if decimals > 0 {
        text.push('.');
        text.extend(digits[split..].iter().map(|d| char::from(b'0' + d)));
    }
    // Excel never shows -0.
    if exact < 0.0 && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        text.insert(0, '-');
    }
    text
}

/// A number through a section without date parts.
pub(super) fn digits(value: f64, tokens: &[Token]) -> Result<String, Unsupported> {
    if let Some(at) = tokens
        .iter()
        .position(|t| matches!(t, Token::Exponent { .. }))
    {
        return scientific(value, tokens, at);
    }
    let mut value = value;
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    for _ in 0..percents {
        value *= 100.0;
    }
    for _ in 0..scaling(tokens) {
        value /= 1000.0;
    }
    Ok(fixed(value, tokens, false))
}

/// Commas that divide by 1000: right before the point, and right after
/// the last digit placeholder (`0.0,` and `#,.#,` both scale).
fn scaling(tokens: &[Token]) -> usize {
    let Some(last_digit) = tokens.iter().rposition(|t| matches!(t, Token::Digit(_))) else {
        return 0;
    };
    let after = tokens[last_digit + 1..]
        .iter()
        .take_while(|t| **t == Token::Comma)
        .count();
    let before_point = tokens
        .iter()
        .position(|t| *t == Token::Point)
        .filter(|&p| p <= last_digit)
        .map_or(0, |p| {
            tokens[..p]
                .iter()
                .rev()
                .take_while(|t| **t == Token::Comma)
                .count()
        });
    after + before_point
}

/// The placeholders of `tokens`, before and after the point.
fn places(tokens: &[Token]) -> (Vec<char>, Vec<char>) {
    let point = tokens.iter().position(|t| *t == Token::Point);
    let of = |part: &[Token]| -> Vec<char> {
        part.iter()
            .filter_map(|t| match t {
                Token::Digit(c) => Some(*c),
                _ => None,
            })
            .collect()
    };
    match point {
        Some(p) => (of(&tokens[..p]), of(&tokens[p + 1..])),
        None => (of(tokens), Vec::new()),
    }
}

/// Lays `value` out through the placeholders, literals kept in place;
/// `zero_pads` shows every missing integer digit as `0` (Excel does so
/// for a zero mantissa).
fn fixed(value: f64, tokens: &[Token], zero_pads: bool) -> String {
    let point = tokens.iter().position(|t| *t == Token::Point);
    let last_digit = tokens
        .iter()
        .rposition(|t| matches!(t, Token::Digit(_)))
        .unwrap_or(0);
    let int_end = point.unwrap_or(last_digit + 1);
    let first_digit = tokens.iter().position(|t| matches!(t, Token::Digit(_)));
    let grouping = first_digit.is_some_and(|first| {
        tokens[first..int_end.min(tokens.len())]
            .iter()
            .enumerate()
            .any(|(n, t)| {
                *t == Token::Comma
                    && tokens[first + n + 1..]
                        .iter()
                        .take_while(|t| **t != Token::Point)
                        .any(|t| matches!(t, Token::Digit(_)))
            })
    });
    let (int_places, frac_places) = places(tokens);
    let text = rounded(value.abs(), frac_places.len());
    let (int_text, frac_text) = text.split_once('.').unwrap_or((&text, ""));
    let negative = value < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0');

    let pad = |place: char| match place {
        _ if zero_pads => "0",
        '0' => "0",
        '?' => " ",
        _ => "",
    };
    let mut int_joined = right_aligned(int_text.trim_start_matches('0'), &int_places, pad);
    if grouping {
        let digits: String = int_joined.chars().filter(char::is_ascii_digit).collect();
        let pads = int_joined.chars().take_while(|c| *c == ' ').count();
        // A comma that falls among the `?` pads is a space too.
        let spaces = pads
            + (1..)
                .map(|k| 3 * k)
                .take_while(|&c| c < pads + digits.len())
                .filter(|&c| c >= digits.len())
                .count();
        int_joined = format!("{}{}", " ".repeat(spaces), group(&digits));
    }
    let frac_out = fraction(frac_text, &frac_places);

    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let mut int_written = false;
    let mut frac_written = false;
    let mut after_point = false;
    for token in tokens {
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Digit(_) if !after_point => {
                if !int_written {
                    out.push_str(&int_joined);
                    int_written = true;
                }
            }
            Token::Digit(_) => {
                if !frac_written {
                    out.push_str(&frac_out);
                    frac_written = true;
                }
            }
            Token::Point => {
                after_point = true;
                if !int_written {
                    out.push_str(&int_joined);
                    int_written = true;
                }
                out.push('.');
            }
            Token::Percent => out.push('%'),
            _ => {}
        }
    }
    if !int_written && !int_joined.is_empty() {
        out.push_str(&int_joined);
    }
    out
}

/// `digits` right-aligned to `places`; slots without a digit show what
/// `pad` gives, and digits beyond the slots go in front.
fn right_aligned(digits: &str, places: &[char], pad: impl Fn(char) -> &'static str) -> String {
    if places.is_empty() {
        // A section without placeholders shows no number.
        return String::new();
    }
    let mut digits: Vec<char> = digits.chars().collect();
    let mut out: Vec<String> = vec![String::new(); places.len()];
    for slot in (0..places.len()).rev() {
        out[slot] = match digits.pop() {
            Some(d) => d.to_string(),
            None => pad(places[slot]).to_string(),
        };
    }
    let leftover: String = digits.into_iter().collect();
    format!("{leftover}{}", out.concat())
}

/// Fraction digits: trailing zeros under `#` dropped, under `?` spaced.
fn fraction(frac_text: &str, places: &[char]) -> String {
    let chars: Vec<char> = frac_text.chars().collect();
    let keep = places
        .iter()
        .enumerate()
        .rposition(|(n, place)| *place == '0' || chars.get(n).is_some_and(|c| *c != '0'))
        .map_or(0, |p| p + 1);
    let mut out = String::new();
    for (n, place) in places.iter().enumerate() {
        if n < keep {
            out.push(chars.get(n).copied().unwrap_or('0'));
        } else if *place == '?' {
            out.push(' ');
        }
    }
    out
}

fn group(digits: &str) -> String {
    let mut out = String::new();
    for (n, c) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `0.00E+00`, `##0.0E+0`, `#e-#`: with several integer placeholders the
/// exponent is a multiple of their count. Percent signs and commas are
/// shown or dropped but do not scale; the exponent's sign goes right
/// before its digits, after any literal between them and the `E`.
fn scientific(value: f64, tokens: &[Token], at: usize) -> Result<String, Unsupported> {
    let Token::Exponent { plus, upper } = tokens[at] else {
        return Err(Unsupported);
    };
    let mantissa_tokens = &tokens[..at];
    let (int_places, frac_places) = places(mantissa_tokens);
    let step = int_places.len().max(1) as i32;
    let (mut exponent, mut mantissa) = if value == 0.0 {
        (0, 0.0)
    } else {
        let e = value.abs().log10().floor() as i32;
        let e = e.div_euclid(step) * step;
        (e, value.abs() / 10f64.powi(e))
    };
    // Rounding up past the integer places moves the exponent.
    let text = rounded(mantissa, frac_places.len());
    if text.split('.').next().unwrap_or("").len() > step as usize {
        exponent += step;
        mantissa /= 10f64.powi(step);
    }
    let mut out = String::new();
    if value < 0.0 {
        out.push('-');
    }
    out.push_str(&fixed(mantissa, mantissa_tokens, value == 0.0));
    out.push(if upper { 'E' } else { 'e' });
    let sign = if exponent < 0 {
        "-"
    } else if plus {
        "+"
    } else {
        ""
    };
    let rest = &tokens[at + 1..];
    let exp_places: Vec<char> = rest
        .iter()
        .filter_map(|t| match t {
            Token::Digit(c) => Some(*c),
            _ => None,
        })
        .collect();
    let exp_text = right_aligned(&exponent.unsigned_abs().to_string(), &exp_places, |place| {
        if place == '0' {
            "0"
        } else if place == '?' {
            " "
        } else {
            ""
        }
    });
    let mut written = false;
    for token in rest {
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Digit(_) if !written => {
                out.push_str(sign);
                out.push_str(&exp_text);
                written = true;
            }
            Token::Percent => out.push('%'),
            _ => {}
        }
    }
    if !written {
        out.push_str(sign);
        out.push_str(&exp_text);
    }
    Ok(out)
}
