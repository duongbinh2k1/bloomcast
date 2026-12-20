//! A format code → sections of tokens: literals, digit placeholders,
//! separators, date parts, colours and conditions.

use super::Unsupported;
use crate::drawingml::Rgb;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Literal(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+`/`E-` (`upper` for `E`, else `e`); the exponent's placeholders
    /// follow.
    Exponent {
        plus: bool,
        upper: bool,
    },
    Text,
    General,
    Date(DatePart),
    /// `/`, for fractions.
    Slash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DatePart {
    Year(usize),
    /// `m` run: month, or minutes next to hours or seconds.
    Month(usize),
    Minute(usize),
    Day(usize),
    Hour(usize),
    Second(usize),
    /// Digits of fractions of a second (`.0`, `.00`).
    Fraction(usize),
    /// `AM/PM` (`full`), or `A/P` in the case it is written in.
    AmPm {
        full: bool,
        lower: bool,
    },
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
}

impl DatePart {
    pub(super) fn is_elapsed(self) -> bool {
        matches!(
            self,
            Self::ElapsedHours(_) | Self::ElapsedMinutes(_) | Self::ElapsedSeconds(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Condition {
    Lt(f64),
    Le(f64),
    Gt(f64),
    Ge(f64),
    Eq(f64),
    Ne(f64),
}

impl Condition {
    pub(super) fn holds(self, x: f64) -> bool {
        match self {
            Self::Lt(v) => x < v,
            Self::Le(v) => x <= v,
            Self::Gt(v) => x > v,
            Self::Ge(v) => x >= v,
            Self::Eq(v) => x == v,
            Self::Ne(v) => x != v,
        }
    }

    /// The condition only takes negative numbers (`[<0]`, `[<=-1]`).
    pub(super) fn negative_only(self) -> bool {
        match self {
            Self::Lt(v) => v <= 0.0,
            Self::Le(v) | Self::Eq(v) => v < 0.0,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Section {
    pub tokens: Vec<Token>,
    pub colour: Option<Rgb>,
    pub condition: Option<Condition>,
}

impl Section {
    pub(super) fn is_date(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Date(_)))
    }

    pub(super) fn is_general(&self) -> bool {
        self.tokens.contains(&Token::General)
    }
}

/// Most digits a fraction of a second may have (Excel stops at three; more
/// would overflow the integer arithmetic in [`super::date`]).
const MAX_SECOND_DIGITS: usize = 9;

pub(super) fn parse(code: &str) -> Result<Vec<Section>, Unsupported> {
    let chars: Vec<char> = code.chars().collect();
    let mut sections = vec![Section::default()];
    let mut i = 0;
    while i < chars.len() {
        let section = sections.last_mut().expect("one section at least");
        let c = chars[i];
        match c {
            ';' => sections.push(Section::default()),
            '"' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(chars.len(), |p| i + 1 + p);
                let s: String = chars[i + 1..end].iter().collect();
                literal(section, &s);
                i = end;
            }
            '\\' => {
                if let Some(&next) = chars.get(i + 1) {
                    literal(section, &next.to_string());
                    i += 1;
                }
            }
            '_' => {
                // Space as wide as the next character.
                literal(section, " ");
                i += 1;
            }
            '*' => i += 1, // repeat to fill the cell: dropped
            '[' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&c| c == ']')
                    .map_or(chars.len(), |p| i + 1 + p);
                let inner: String = chars[i + 1..end].iter().collect();
                bracket(section, &inner)?;
                i = end;
            }
            '0' | '#' | '?' => section.tokens.push(Token::Digit(c)),
            '.' => {
                // `.0` right after seconds is a fraction of a second.
                let after_seconds = matches!(
                    section.tokens.last(),
                    Some(Token::Date(
                        DatePart::Second(_) | DatePart::ElapsedSeconds(_)
                    ))
                );
                let zeros = chars[i + 1..].iter().take_while(|&&c| c == '0').count();
                if after_seconds && zeros > MAX_SECOND_DIGITS {
                    return Err(Unsupported);
                }
                if after_seconds && zeros > 0 {
                    section.tokens.push(Token::Date(DatePart::Fraction(zeros)));
                    i += zeros;
                } else {
                    section.tokens.push(Token::Point);
                }
            }
            ',' => section.tokens.push(Token::Comma),
            '%' => section.tokens.push(Token::Percent),
            '@' => section.tokens.push(Token::Text),
            '/' => section.tokens.push(Token::Slash),
            'E' | 'e' if matches!(chars.get(i + 1), Some('+' | '-')) => {
                section.tokens.push(Token::Exponent {
                    plus: chars[i + 1] == '+',
                    upper: c == 'E',
                });
                i += 1;
            }
            _ if starts_with_ci(&chars[i..], "general") => {
                section.tokens.push(Token::General);
                i += 6;
            }
            _ if starts_with_ci(&chars[i..], "am/pm") => {
                let part = DatePart::AmPm {
                    full: true,
                    lower: false,
                };
                section.tokens.push(Token::Date(part));
                i += 4;
            }
            _ if starts_with_ci(&chars[i..], "a/p") => {
                let part = DatePart::AmPm {
                    full: false,
                    lower: c == 'a',
                };
                section.tokens.push(Token::Date(part));
                i += 2;
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let lower = c.to_ascii_lowercase();
                let run = chars[i..]
                    .iter()
                    .take_while(|c| c.to_ascii_lowercase() == lower)
                    .count();
                let part = match lower {
                    'y' => DatePart::Year(run),
                    'm' => DatePart::Month(run),
                    'd' => DatePart::Day(run),
                    'h' => DatePart::Hour(run),
                    _ => DatePart::Second(run),
                };
                section.tokens.push(Token::Date(part));
                i += run - 1;
            }
            // Characters Excel shows as they are.
            c => literal(section, &c.to_string()),
        }
        i += 1;
    }
    for section in &mut sections {
        minutes(&mut section.tokens);
        elapsed(&mut section.tokens);
        if section.tokens.contains(&Token::Slash)
            && section.tokens.iter().any(|t| matches!(t, Token::Digit(_)))
            && !section.is_date()
        {
            return Err(Unsupported);
        }
        leading_commas(&mut section.tokens);
        // A slash in a date is a separator.
        for token in &mut section.tokens {
            if *token == Token::Slash {
                *token = Token::Literal("/".to_string());
            }
        }
    }
    Ok(sections)
}

/// Appends literal text, joined to a literal just before.
fn literal(section: &mut Section, s: &str) {
    match section.tokens.last_mut() {
        Some(Token::Literal(last)) => last.push_str(s),
        _ => section.tokens.push(Token::Literal(s.to_string())),
    }
}

fn starts_with_ci(chars: &[char], word: &str) -> bool {
    chars.len() >= word.len()
        && chars
            .iter()
            .zip(word.chars())
            .all(|(a, b)| a.to_ascii_lowercase() == b)
}

/// `[Red]`, `[$₫-42A]`, `[>=100]`, `[h]`…
fn bracket(section: &mut Section, inner: &str) -> Result<(), Unsupported> {
    let lower = inner.to_ascii_lowercase();
    let named = match lower.as_str() {
        "black" => Some(Rgb(0, 0, 0)),
        "blue" => Some(Rgb(0, 0, 255)),
        "cyan" => Some(Rgb(0, 255, 255)),
        "green" => Some(Rgb(0, 255, 0)),
        "magenta" => Some(Rgb(255, 0, 255)),
        "red" => Some(Rgb(255, 0, 0)),
        "white" => Some(Rgb(255, 255, 255)),
        "yellow" => Some(Rgb(255, 255, 0)),
        _ => None,
    };
    if named.is_some() {
        section.colour = named;
        return Ok(());
    }
    if let Some(n) = lower
        .strip_prefix("color")
        .and_then(|n| n.parse::<usize>().ok())
    {
        section.colour = indexed_colour(n);
        return Ok(());
    }
    if let Some(currency) = inner.strip_prefix('$') {
        let symbol = currency.split('-').next().unwrap_or_default();
        if !symbol.is_empty() {
            literal(section, symbol);
        }
        return Ok(());
    }
    let run_of = |c: char| !lower.is_empty() && lower.chars().all(|x| x == c);
    let part = if run_of('h') {
        Some(DatePart::ElapsedHours(lower.len()))
    } else if run_of('m') {
        Some(DatePart::ElapsedMinutes(lower.len()))
    } else if run_of('s') {
        Some(DatePart::ElapsedSeconds(lower.len()))
    } else {
        None
    };
    if let Some(part) = part {
        section.tokens.push(Token::Date(part));
        return Ok(());
    }
    for (op, make) in [
        ("<=", Condition::Le as fn(f64) -> Condition),
        (">=", Condition::Ge),
        ("<>", Condition::Ne),
        ("<", Condition::Lt),
        (">", Condition::Gt),
        ("=", Condition::Eq),
    ] {
        if let Some(v) = inner.strip_prefix(op) {
            let v = v.trim().parse().map_err(|_| Unsupported)?;
            section.condition = Some(make(v));
            return Ok(());
        }
    }
    // Locale and calendar tags such as `[DBNum1]` change the digits shown.
    Err(Unsupported)
}

fn indexed_colour(n: usize) -> Option<Rgb> {
    // [Color1]…[Color56] are palette entries 8…63.
    const PALETTE: [u32; 8] = [
        0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
    ];
    let v = *PALETTE.get(n.checked_sub(1)?)?;
    Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// An `m` run is minutes right after an hour or a second, or right
/// before a second.
fn minutes(tokens: &mut [Token]) {
    let dates: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t, Token::Date(_)))
        .map(|(i, _)| i)
        .collect();
    for (k, &i) in dates.iter().enumerate() {
        let Token::Date(DatePart::Month(run)) = tokens[i] else {
            continue;
        };
        if run > 2 {
            continue;
        }
        let before = k
            .checked_sub(1)
            .map(|p| &tokens[dates[p]])
            .is_some_and(|t| {
                matches!(
                    t,
                    Token::Date(
                        DatePart::Hour(_)
                            | DatePart::ElapsedHours(_)
                            | DatePart::Second(_)
                            | DatePart::ElapsedSeconds(_)
                    )
                )
            });
        let after = dates.get(k + 1).map(|&n| &tokens[n]).is_some_and(|t| {
            matches!(
                t,
                Token::Date(DatePart::Second(_) | DatePart::ElapsedSeconds(_))
            )
        });
        if before || after {
            tokens[i] = Token::Date(DatePart::Minute(run));
        }
    }
}

/// Where a unit is elapsed (`[h]`), its plain runs are elapsed too:
/// Excel shows 75 for both `[h]` and `h` of 3 days and 3 hours.
fn elapsed(tokens: &mut [Token]) {
    let has = |f: fn(&DatePart) -> bool| tokens.iter().any(|t| matches!(t, Token::Date(p) if f(p)));
    let hours = has(|p| matches!(p, DatePart::ElapsedHours(_)));
    let minutes = has(|p| matches!(p, DatePart::ElapsedMinutes(_)));
    let seconds = has(|p| matches!(p, DatePart::ElapsedSeconds(_)));
    for token in tokens {
        if let Token::Date(part) = token {
            *part = match *part {
                DatePart::Hour(n) if hours => DatePart::ElapsedHours(n),
                DatePart::Minute(n) if minutes => DatePart::ElapsedMinutes(n),
                DatePart::Second(n) if seconds => DatePart::ElapsedSeconds(n),
                p => p,
            };
        }
    }
}

/// Commas before the first digit placeholder are shown as they are.
fn leading_commas(tokens: &mut [Token]) {
    let first = tokens
        .iter()
        .position(|t| matches!(t, Token::Digit(_)))
        .unwrap_or(0);
    for token in &mut tokens[..first] {
        if *token == Token::Comma {
            *token = Token::Literal(",".to_string());
        }
    }
}
