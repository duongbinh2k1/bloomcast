//! Excel number formats: a value and a format code → the text Excel shows,
//! with the colour a `[Red]`-style section sets. Covers sections and
//! conditions, digit placeholders, grouping and scaling commas, percent,
//! scientific notation, literals, currency tags, dates and times (en-US
//! names, `.` decimal point and `,` grouping, as LibreOffice prints them);
//! fractions are refused so the caller can fall back.

use crate::drawingml::Rgb;

/// Shown text, and the colour its section asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub text: String,
    pub colour: Option<Rgb>,
}

/// A format this module cannot show faithfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Literal(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+`/`E-` and the exponent's placeholders.
    Exponent {
        plus: bool,
    },
    Text,
    General,
    Date(DatePart),
    /// `/`, for fractions.
    Slash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DatePart {
    Year(usize),
    /// `m` run: month, or minutes when next to hours or seconds.
    Month(usize),
    Minute(usize),
    Day(usize),
    Hour(usize),
    Second(usize),
    /// Digits of fractions of a second (`.0`, `.00`).
    Fraction(usize),
    AmPm(bool),
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Condition {
    Lt(f64),
    Le(f64),
    Gt(f64),
    Ge(f64),
    Eq(f64),
    Ne(f64),
}

impl Condition {
    fn holds(self, x: f64) -> bool {
        match self {
            Self::Lt(v) => x < v,
            Self::Le(v) => x <= v,
            Self::Gt(v) => x > v,
            Self::Ge(v) => x >= v,
            Self::Eq(v) => x == v,
            Self::Ne(v) => x != v,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Section {
    tokens: Vec<Token>,
    colour: Option<Rgb>,
    condition: Option<Condition>,
}

impl Section {
    fn is_date(&self) -> bool {
        self.tokens.iter().any(|t| matches!(t, Token::Date(_)))
    }

    fn is_general(&self) -> bool {
        self.tokens.contains(&Token::General)
    }
}

/// Formats a number.
pub fn number(value: f64, code: &str, date1904: bool) -> Result<Shown, Unsupported> {
    let sections = parse(code)?;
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
        date(shown_value, &section.tokens, date1904)?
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
        digits(shown_value, &section.tokens)?
    };
    Ok(Shown {
        text,
        colour: section.colour,
    })
}

/// Formats text: through the fourth section or a lone `@` section.
pub fn text(value: &str, code: &str) -> Shown {
    let Ok(sections) = parse(code) else {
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

/// The section for `value`, and whether the sign is shown by the number
/// itself (only in a section that is not the negative one).
fn pick<'a>(sections: &[&'a Section], value: f64) -> (Option<&'a Section>, bool) {
    let conditional = sections.iter().any(|s| s.condition.is_some());
    if conditional {
        for (i, section) in sections.iter().enumerate() {
            match section.condition {
                Some(c) if c.holds(value) => return (Some(section), i > 0 && value < 0.0),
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

fn parse(code: &str) -> Result<Vec<Section>, Unsupported> {
    let chars: Vec<char> = code.chars().collect();
    let mut sections = vec![Section::default()];
    let mut i = 0;
    let literal = |section: &mut Section, s: &str| match section.tokens.last_mut() {
        Some(Token::Literal(last)) => last.push_str(s),
        _ => section.tokens.push(Token::Literal(s.to_string())),
    };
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
                });
                i += 1;
            }
            _ if starts_with_ci(&chars[i..], "general") => {
                section.tokens.push(Token::General);
                i += 6;
            }
            _ if starts_with_ci(&chars[i..], "am/pm") => {
                section.tokens.push(Token::Date(DatePart::AmPm(true)));
                i += 4;
            }
            _ if starts_with_ci(&chars[i..], "a/p") => {
                section.tokens.push(Token::Date(DatePart::AmPm(false)));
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
        if section.tokens.contains(&Token::Slash)
            && section.tokens.iter().any(|t| matches!(t, Token::Digit(_)))
            && !section.is_date()
        {
            return Err(Unsupported);
        }
    }
    // A slash in a date is a separator.
    for section in &mut sections {
        for token in &mut section.tokens {
            if *token == Token::Slash {
                *token = Token::Literal("/".to_string());
            }
        }
    }
    Ok(sections)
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
            match section.tokens.last_mut() {
                Some(Token::Literal(last)) => last.push_str(symbol),
                _ => section.tokens.push(Token::Literal(symbol.to_string())),
            }
        }
        return Ok(());
    }
    let elapsed = |c: char| !lower.is_empty() && lower.chars().all(|x| x == c);
    if elapsed('h') {
        section
            .tokens
            .push(Token::Date(DatePart::ElapsedHours(lower.len())));
        return Ok(());
    }
    if elapsed('m') {
        section
            .tokens
            .push(Token::Date(DatePart::ElapsedMinutes(lower.len())));
        return Ok(());
    }
    if elapsed('s') {
        section
            .tokens
            .push(Token::Date(DatePart::ElapsedSeconds(lower.len())));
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

/// An `m` run is minutes right after an hour or right before a second.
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
                    Token::Date(DatePart::Hour(_) | DatePart::ElapsedHours(_))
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

fn digits(value: f64, tokens: &[Token]) -> Result<String, Unsupported> {
    let mut value = value;
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    for _ in 0..percents {
        value *= 100.0;
    }
    if let Some(at) = tokens
        .iter()
        .position(|t| matches!(t, Token::Exponent { .. }))
    {
        return scientific(value, tokens, at);
    }
    let last_digit = tokens
        .iter()
        .rposition(|t| matches!(t, Token::Digit(_)))
        .unwrap_or(0);
    let point = tokens.iter().position(|t| *t == Token::Point);
    // Commas right after the last integer placeholder divide by 1000.
    let int_end = point.unwrap_or(last_digit + 1);
    let mut scaling = 0;
    let mut k = int_end;
    while k > 0 && tokens.get(k - 1) == Some(&Token::Comma) {
        scaling += 1;
        k -= 1;
    }
    if point.is_none() {
        let mut k = last_digit + 1;
        while tokens.get(k) == Some(&Token::Comma) {
            scaling += 1;
            k += 1;
        }
    }
    for _ in 0..scaling {
        value /= 1000.0;
    }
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
    let frac_places: Vec<char> = point.map_or_else(Vec::new, |p| {
        tokens[p + 1..]
            .iter()
            .filter_map(|t| match t {
                Token::Digit(c) => Some(*c),
                _ => None,
            })
            .collect()
    });
    let int_places: Vec<char> = tokens[..point.unwrap_or(tokens.len())]
        .iter()
        .filter_map(|t| match t {
            Token::Digit(c) => Some(*c),
            _ => None,
        })
        .collect();
    let text = rounded(value.abs(), frac_places.len());
    let (int_text, frac_text) = text.split_once('.').unwrap_or((&text, ""));
    let negative = value < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0');

    // Integer digits, right-aligned to the placeholders.
    let mut int_digits: Vec<char> = int_text.trim_start_matches('0').chars().collect();
    let mut int_out: Vec<String> = vec![String::new(); int_places.len()];
    for slot in (0..int_places.len()).rev() {
        if let Some(d) = int_digits.pop() {
            int_out[slot] = d.to_string();
        } else {
            int_out[slot] = match int_places[slot] {
                '0' => "0".to_string(),
                '?' => " ".to_string(),
                _ => String::new(),
            };
        }
    }
    let leftover: String = int_digits.into_iter().collect();
    if let Some(first) = int_out.first_mut() {
        *first = format!("{leftover}{first}");
    }
    let mut int_joined: String = int_out.concat();
    if grouping {
        let digits: String = int_joined.chars().filter(char::is_ascii_digit).collect();
        int_joined = group(&digits);
    }
    let mut frac_out = String::new();
    let frac_chars: Vec<char> = frac_text.chars().collect();
    let keep = frac_places
        .iter()
        .enumerate()
        .rposition(|(n, place)| *place == '0' || frac_chars.get(n).is_some_and(|c| *c != '0'))
        .map_or(0, |p| p + 1);
    for (n, place) in frac_places.iter().enumerate() {
        let digit = frac_chars.get(n).copied().unwrap_or('0');
        if n < keep {
            frac_out.push(digit);
        } else if *place == '?' {
            frac_out.push(' ');
        }
    }

    // Lay out: literals in place, the integer block at its first placeholder.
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
            Token::Text => {}
            _ => {}
        }
    }
    if !int_written && !int_joined.is_empty() {
        out.push_str(&int_joined);
    }
    Ok(out)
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

fn scientific(value: f64, tokens: &[Token], at: usize) -> Result<String, Unsupported> {
    let Token::Exponent { plus } = tokens[at] else {
        return Err(Unsupported);
    };
    let mantissa_tokens = &tokens[..at];
    let point = mantissa_tokens.iter().position(|t| *t == Token::Point);
    let int_places = mantissa_tokens[..point.unwrap_or(at)]
        .iter()
        .filter(|t| matches!(t, Token::Digit(_)))
        .count()
        .max(1);
    let engineering =
        int_places > 1 && mantissa_tokens[..point.unwrap_or(at)].contains(&Token::Digit('#'));
    let decimals = point.map_or(0, |p| {
        mantissa_tokens[p + 1..]
            .iter()
            .filter(|t| matches!(t, Token::Digit(_)))
            .count()
    });
    let exp_digits = tokens[at + 1..]
        .iter()
        .take_while(|t| matches!(t, Token::Digit(_)))
        .count()
        .max(1);
    let (mut exponent, mut mantissa) = if value == 0.0 {
        (0, 0.0)
    } else {
        let e = value.abs().log10().floor() as i32;
        let e = if engineering {
            e.div_euclid(int_places as i32) * int_places as i32
        } else {
            e - (int_places as i32 - 1)
        };
        (e, value.abs() / 10f64.powi(e))
    };
    let mut text = rounded(mantissa, decimals);
    // Rounding up to the next power of ten moves the exponent.
    if text.split('.').next().unwrap_or("").len() > int_places && !engineering {
        exponent += 1;
        mantissa /= 10.0;
        text = rounded(mantissa, decimals);
    }
    let sign = if exponent < 0 {
        "-"
    } else if plus {
        "+"
    } else {
        ""
    };
    let negative = if value < 0.0 { "-" } else { "" };
    let literal_after: String = tokens[at + 1..]
        .iter()
        .skip_while(|t| matches!(t, Token::Digit(_)))
        .filter_map(|t| match t {
            Token::Literal(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    Ok(format!(
        "{negative}{text}E{sign}{:0width$}{literal_after}",
        exponent.abs(),
        width = exp_digits
    ))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Calendar date of a serial day (days since 1899-12-30, or since
/// 1904-01-01 in the 1904 system), with Excel's fake 1900-02-29 (serial 60).
pub fn civil(serial: i64, date1904: bool) -> (i64, u32, u32) {
    if !date1904 && serial == 60 {
        return (1900, 2, 29);
    }
    if !date1904 && serial == 0 {
        // Excel's day before 1900-01-01.
        return (1900, 1, 0);
    }
    let days = if date1904 {
        serial + 1462
    } else if serial < 60 {
        serial + 1
    } else {
        serial
    };
    // Days since 1899-12-30 → days since 1970-01-01.
    let z = days - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn date(value: f64, tokens: &[Token], date1904: bool) -> Result<String, Unsupported> {
    if value < 0.0 || value > 2_958_465.999_999 {
        // Excel fills the cell with #.
        return Ok("########".to_string());
    }
    let fraction_digits = tokens
        .iter()
        .find_map(|t| match t {
            Token::Date(DatePart::Fraction(n)) => Some(*n),
            _ => None,
        })
        .unwrap_or(0);
    let unit = 86_400.0 * 10f64.powi(fraction_digits as i32);
    let total = (value * unit).round() as i64;
    let per_second = 10i64.pow(fraction_digits as u32);
    let days = total.div_euclid(86_400 * per_second);
    let in_day = total.rem_euclid(86_400 * per_second);
    let seconds_in_day = in_day / per_second;
    let sub = in_day % per_second;
    let (year, month, day) = civil(days, date1904);
    let hour = seconds_in_day / 3600;
    let minute = seconds_in_day / 60 % 60;
    let second = seconds_in_day % 60;
    let twelve = tokens
        .iter()
        .any(|t| matches!(t, Token::Date(DatePart::AmPm(_))));
    let weekday = (days + if date1904 { 5 } else { 6 }).rem_euclid(7) as usize;
    let mut out = String::new();
    for token in tokens {
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Date(part) => match *part {
                DatePart::Year(n) if n <= 2 => out.push_str(&format!("{:02}", year % 100)),
                DatePart::Year(_) => out.push_str(&format!("{year:04}")),
                DatePart::Month(1) => out.push_str(&month.to_string()),
                DatePart::Month(2) => out.push_str(&format!("{month:02}")),
                DatePart::Month(3) => out.push_str(&MONTHS[month as usize - 1][..3]),
                DatePart::Month(5) => out.push_str(&MONTHS[month as usize - 1][..1]),
                DatePart::Month(_) => out.push_str(MONTHS[month as usize - 1]),
                DatePart::Day(1) => out.push_str(&day.to_string()),
                DatePart::Day(2) => out.push_str(&format!("{day:02}")),
                DatePart::Day(3) => out.push_str(&DAYS[weekday][..3]),
                DatePart::Day(_) => out.push_str(DAYS[weekday]),
                DatePart::Hour(n) => {
                    let h = if twelve {
                        let h = hour % 12;
                        if h == 0 { 12 } else { h }
                    } else {
                        hour
                    };
                    out.push_str(&pad(h, n));
                }
                DatePart::Minute(n) => out.push_str(&pad(minute, n)),
                DatePart::Second(n) => out.push_str(&pad(second, n)),
                DatePart::Fraction(n) => out.push_str(&format!(".{sub:0n$}")),
                DatePart::AmPm(full) => out.push_str(match (hour < 12, full) {
                    (true, true) => "AM",
                    (false, true) => "PM",
                    (true, false) => "A",
                    (false, false) => "P",
                }),
                DatePart::ElapsedHours(n) => {
                    out.push_str(&pad(days * 24 + hour, n));
                }
                DatePart::ElapsedMinutes(n) => {
                    out.push_str(&pad((days * 24 + hour) * 60 + minute, n));
                }
                DatePart::ElapsedSeconds(n) => {
                    out.push_str(&pad(days * 86_400 + seconds_in_day, n));
                }
            },
            Token::Digit(c) => out.push(*c),
            Token::Point => out.push('.'),
            Token::Comma => out.push(','),
            Token::Percent => out.push('%'),
            _ => {}
        }
    }
    Ok(out)
}

fn pad(value: i64, width: usize) -> String {
    format!("{value:0width$}", width = width.min(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(value: f64, code: &str) -> String {
        number(value, code, false).unwrap().text
    }

    #[test]
    fn digits_grouping_and_decimals() {
        assert_eq!(show(1234567.891, "#,##0"), "1,234,568");
        assert_eq!(show(1234567.891, "#,##0.00"), "1,234,567.89");
        assert_eq!(show(0.5, "0.00"), "0.50");
        assert_eq!(show(0.5, "#.##"), ".5");
        assert_eq!(show(1.005, "0.00"), "1.01");
        assert_eq!(show(-1234.5, "#,##0"), "-1,235");
        assert_eq!(show(7.0, "000"), "007");
        assert_eq!(show(0.0, "#,##0"), "0");
        assert_eq!(show(1250000.0, "#,##0\" ₫\""), "1,250,000 ₫");
        assert_eq!(show(1250000.0, "#,##0,\"k\""), "1,250k");
        assert_eq!(show(1.5, "0.0??"), "1.5  ");
        assert_eq!(show(-2.0, "0.00"), "-2.00");
        assert_eq!(show(-0.001, "0.00"), "0.00");
    }

    #[test]
    fn sections_colours_and_conditions() {
        let code = "#,##0_);[Red](#,##0);\"-\"";
        assert_eq!(show(1000.0, code), "1,000 ");
        let negative = number(-1000.0, code, false).unwrap();
        assert_eq!(negative.text, "(1,000)");
        assert_eq!(negative.colour, Some(Rgb(255, 0, 0)));
        assert_eq!(show(0.0, code), "-");
        assert_eq!(show(150.0, "[>=100]\"big\";\"small\""), "big");
        assert_eq!(show(5.0, "[>=100]\"big\";\"small\""), "small");
        assert_eq!(show(1234.5, "[$₫-42A] #,##0"), "₫ 1,235");
        assert_eq!(show(1234.5, "[$-409]#,##0.0"), "1,234.5");
    }

    #[test]
    fn percent_scientific_and_general() {
        assert_eq!(show(0.08, "0%"), "8%");
        assert_eq!(show(0.0825, "0.00%"), "8.25%");
        assert_eq!(show(12345.0, "0.00E+00"), "1.23E+04");
        assert_eq!(show(0.00012, "0.00E+00"), "1.20E-04");
        assert_eq!(show(12345.0, "##0.0E+0"), "12.3E+3");
        assert_eq!(show(1.0 / 3.0, "General"), "0.333333333");
        assert_eq!(show(1234567.0, "General"), "1234567");
        assert_eq!(show(123456789012.0, "General"), "1.23457E+11");
        assert_eq!(show(0.1 + 0.2, "General"), "0.3");
        assert!(number(0.5, "# ?/?", false).is_err());
    }

    #[test]
    fn dates_and_times() {
        // 2026-12-31 is serial 46387.
        assert_eq!(show(46387.0, "dd/mm/yyyy"), "31/12/2026");
        assert_eq!(show(46387.0, "d-mmm-yy"), "31-Dec-26");
        assert_eq!(show(46387.0, "dddd, mmmm d"), "Thursday, December 31");
        assert_eq!(show(46387.75, "h:mm AM/PM"), "6:00 PM");
        assert_eq!(show(46387.5 + 61.0 / 86400.0, "hh:mm:ss"), "12:01:01");
        assert_eq!(show(1.5, "[h]:mm"), "36:00");
        assert_eq!(show(46387.25, "yyyy-mm-dd hh:mm"), "2026-12-31 06:00");
        assert_eq!(show(60.0, "yyyy-mm-dd"), "1900-02-29");
        assert_eq!(show(61.0, "yyyy-mm-dd"), "1900-03-01");
        assert_eq!(show(1.0, "yyyy-mm-dd"), "1900-01-01");
        assert_eq!(number(0.0, "yyyy-mm-dd", true).unwrap().text, "1904-01-01");
    }

    #[test]
    fn text_sections() {
        assert_eq!(text("abc", "0;0;0;\"[\"@\"]\"").text, "[abc]");
        assert_eq!(text("abc", "@\" kg\"").text, "abc kg");
        assert_eq!(text("abc", "#,##0").text, "abc");
    }
}
