//! `date` formatter: ISO dates (`2026-12-12`, `2026-12-12T08:30:00+07:00`)
//! printed with tokens (`DD/MM/YYYY`) and `[literal]` text.

/// Tokens, longest first so `YYYY` wins over `YY`.
const TOKENS: &[&str] = &[
    "YYYY", "YY", "MM", "M", "DD", "D", "HH", "H", "mm", "m", "ss", "s",
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct DateTime {
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

fn number(text: &str, digits: usize) -> Option<u32> {
    (text.len() == digits && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl DateTime {
    /// `YYYY-MM-DD`, optionally followed by `T` (or a space) and `HH:mm[:ss[.fff]]`
    /// and a zone (`Z`, `+07:00`), which is ignored: the time prints as written.
    pub fn parse(text: &str) -> Result<Self, String> {
        let shape = || format!("expected a date like YYYY-MM-DD, found \"{text}\"");
        let text = text.trim();
        let date = text.get(..10).ok_or_else(shape)?;
        let rest = text.get(10..).unwrap_or_default();
        let mut parts = date.split('-');
        let (year, month, day) = match (parts.next(), parts.next(), parts.next()) {
            (Some(y), Some(m), Some(d)) => (number(y, 4), number(m, 2), number(d, 2)),
            _ => return Err(shape()),
        };
        let (Some(year), Some(month), Some(day)) = (year, month, day) else {
            return Err(shape());
        };
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(format!("\"{text}\" is not a valid date"));
        }
        let (mut hour, mut minute, mut second) = (0, 0, 0);
        if let Some(time) = rest.strip_prefix(['T', ' ']) {
            let time = time.trim_end_matches('Z');
            let time = time.split(['+', '-']).next().unwrap_or_default();
            let time = time.split('.').next().unwrap_or_default();
            let fields: Vec<&str> = time.split(':').collect();
            let field = |i: usize| fields.get(i).map_or(Some(0), |f| number(f, 2));
            match (fields.len(), field(0), field(1), field(2)) {
                (2 | 3, Some(h), Some(m), Some(s)) if h < 24 && m < 60 && s < 61 => {
                    (hour, minute, second) = (h, m, s);
                }
                _ => return Err(format!("\"{text}\" is not a valid date and time")),
            }
        } else if !rest.is_empty() {
            return Err(shape());
        }
        Ok(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    pub fn format(&self, pattern: &str) -> String {
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(c) = rest.chars().next() {
            if c == '[' {
                let end = rest.find(']').unwrap_or(rest.len());
                out.push_str(&rest[1..end]);
                rest = rest.get(end + 1..).unwrap_or_default();
                continue;
            }
            match TOKENS.iter().find(|t| rest.starts_with(**t)) {
                Some(token) => {
                    out.push_str(&self.token(token));
                    rest = &rest[token.len()..];
                }
                None => {
                    out.push(c);
                    rest = &rest[c.len_utf8()..];
                }
            }
        }
        out
    }

    fn token(&self, token: &str) -> String {
        match token {
            "YYYY" => format!("{:04}", self.year),
            "YY" => format!("{:02}", self.year % 100),
            "MM" => format!("{:02}", self.month),
            "M" => self.month.to_string(),
            "DD" => format!("{:02}", self.day),
            "D" => self.day.to_string(),
            "HH" => format!("{:02}", self.hour),
            "H" => self.hour.to_string(),
            "mm" => format!("{:02}", self.minute),
            "m" => self.minute.to_string(),
            "ss" => format!("{:02}", self.second),
            _ => self.second.to_string(),
        }
    }
}
