//! Excel number formats: a value and a format code → the text Excel shows,
//! with the colour a `[Red]`-style section sets. Covers sections and
//! conditions, digit placeholders, grouping and scaling commas, percent,
//! scientific notation, literals, currency tags, dates, times and elapsed
//! times (en-US names, `.` decimal point and `,` grouping, as LibreOffice
//! prints them); fractions are refused so the caller can fall back.
//!
//! `parse` reads a code into sections of tokens, `digits` lays out numbers
//! and `date` dates and times.

mod date;
mod digits;
mod parse;
#[cfg(test)]
mod tests;

pub use date::{civil, serial};
pub use digits::general;

use crate::drawingml::Rgb;
use parse::{Section, Token};

/// Shown text, and the colour its section asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub text: String,
    pub colour: Option<Rgb>,
}

/// A format this module cannot show faithfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

/// Formats a number.
pub fn number(value: f64, code: &str, date1904: bool) -> Result<Shown, Unsupported> {
    let sections = parse::parse(code)?;
    let numeric: Vec<&Section> = sections.iter().take(3).collect();
    let (section, signed) = pick(&numeric, value);
    let Some(section) = section else {
        return Ok(Shown {
            text: general(value),
            colour: None,
        });
    };
    let shown_value = if signed { value } else { value.abs() };
    let text = if section.is_date() {
        date::date(shown_value, &section.tokens, date1904)
    } else if section.is_general() {
        let mut out = String::new();
        for token in &section.tokens {
            match token {
                Token::General => out.push_str(&general(shown_value)),
                Token::Literal(s) => out.push_str(s),
                _ => {}
            }
        }
        out
    } else {
        digits::digits(shown_value, &section.tokens)?
    };
    Ok(Shown {
        text,
        colour: section.colour,
    })
}

/// Formats text: through the fourth section or a lone `@` section.
pub fn text(value: &str, code: &str) -> Shown {
    let Ok(sections) = parse::parse(code) else {
        return plain(value);
    };
    let section = match sections.len() {
        4.. => sections.get(3),
        1 if sections[0].tokens.contains(&Token::Text) => sections.first(),
        _ => None,
    };
    let Some(section) = section else {
        return plain(value);
    };
    let mut out = String::new();
    for token in &section.tokens {
        match token {
            Token::Text => out.push_str(value),
            Token::Literal(s) => out.push_str(s),
            _ => {}
        }
    }
    Shown {
        text: out,
        colour: section.colour,
    }
}

fn plain(value: &str) -> Shown {
    Shown {
        text: value.to_string(),
        colour: None,
    }
}

/// The section for `value`, and whether the number shows its own sign.
/// Without conditions the negative section shows none (its code has its
/// own minus or parentheses); a section whose condition holds shows it,
/// unless the condition takes negative numbers only (`[<0]`).
fn pick<'a>(sections: &[&'a Section], value: f64) -> (Option<&'a Section>, bool) {
    let conditional = sections.iter().any(|s| s.condition.is_some());
    if conditional {
        for section in sections {
            match section.condition {
                Some(c) if c.holds(value) => return (Some(section), !c.negative_only()),
                Some(_) => {}
                None => return (Some(section), false),
            }
        }
        return (None, true);
    }
    match sections.len() {
        0 => (None, true),
        1 => (Some(sections[0]), true),
        2 => {
            if value < 0.0 {
                (Some(sections[1]), false)
            } else {
                (Some(sections[0]), true)
            }
        }
        _ => {
            if value < 0.0 {
                (Some(sections[1]), false)
            } else if value == 0.0 {
                (Some(sections[2]), true)
            } else {
                (Some(sections[0]), true)
            }
        }
    }
}
