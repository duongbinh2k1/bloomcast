//! Reading numbers aloud in Vietnamese (`1005` → "một nghìn không trăm linh năm").
//! Conventions: "linh" for a zero tens digit, "mốt" for 1 and "lăm" for 5 after a
//! tens digit, "bốn" (not "tư") for 4, "nghìn", groups of zeros skipped.

use super::decimal::Decimal;

const DIGITS: [&str; 10] = [
    "không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín",
];
/// Digits below a billion are read in groups of three with these units.
const GROUP_UNITS: [&str; 3] = ["triệu", "nghìn", ""];
const BILLION: &str = "tỷ";

fn digit(d: u8) -> &'static str {
    DIGITS[usize::from(d)]
}

/// Tens and units of a group, `tens > 0`.
fn tens(t: u8, u: u8) -> String {
    let head = if t == 1 {
        "mười".to_string()
    } else {
        format!("{} mươi", digit(t))
    };
    match u {
        0 => head,
        1 if t > 1 => format!("{head} mốt"),
        5 => format!("{head} lăm"),
        _ => format!("{head} {}", digit(u)),
    }
}

/// A group of three digits (not all zero). `full` reads a zero hundreds digit
/// ("không trăm"), as every group after the first one needs.
fn group(h: u8, t: u8, u: u8, full: bool) -> String {
    if h == 0 && !full {
        return if t == 0 {
            digit(u).to_string()
        } else {
            tens(t, u)
        };
    }
    let hundreds = format!("{} trăm", digit(h));
    match (t, u) {
        (0, 0) => hundreds,
        (0, u) => format!("{hundreds} linh {}", digit(u)),
        (t, u) => format!("{hundreds} {}", tens(t, u)),
    }
}

/// Up to nine digits (below a billion), `None` when zero.
fn below_billion(digits: &[u8], full: bool) -> Option<String> {
    let padded: Vec<u8> = std::iter::repeat_n(0, 9 - digits.len())
        .chain(digits.iter().copied())
        .collect();
    let mut parts: Vec<String> = Vec::new();
    for (chunk, unit) in padded.chunks(3).zip(GROUP_UNITS) {
        if chunk.iter().all(|&d| d == 0) {
            continue;
        }
        let read = group(chunk[0], chunk[1], chunk[2], full || !parts.is_empty());
        parts.push(if unit.is_empty() {
            read
        } else {
            format!("{read} {unit}")
        });
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// An integer given as digits, `None` when zero. Billions are read recursively:
/// `1000000000000` → "một nghìn tỷ".
fn integer(digits: &[u8], full: bool) -> Option<String> {
    if digits.len() <= 9 {
        return below_billion(digits, full);
    }
    let (high, low) = digits.split_at(digits.len() - 9);
    let mut out = integer(high, full).map(|h| format!("{h} {BILLION}"));
    if let Some(rest) = below_billion(low, true) {
        out = Some(match out {
            Some(head) => format!("{head} {rest}"),
            None => rest,
        });
    }
    out
}

fn digits_of(text: &str) -> Vec<u8> {
    text.bytes().map(|b| b - b'0').collect()
}

/// Reads a decimal number in Vietnamese ("âm" for negatives, "phẩy" before the
/// fraction, whose leading zeros are read one by one).
pub(crate) fn read(number: &Decimal) -> String {
    let number = number.trimmed();
    let mut out = String::new();
    if number.negative {
        out.push_str("âm ");
    }
    out.push_str(&integer(&digits_of(&number.int), false).unwrap_or_else(|| digit(0).to_string()));
    if !number.frac.is_empty() {
        out.push_str(" phẩy");
        let significant = number.frac.trim_start_matches('0');
        for _ in 0..number.frac.len() - significant.len() {
            out.push_str(" không");
        }
        if let Some(rest) = integer(&digits_of(significant), false) {
            out.push(' ');
            out.push_str(&rest);
        }
    }
    out
}
