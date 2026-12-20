//! Dates, times and elapsed times through a section with date parts.

use super::parse::{DatePart, Token};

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

/// The largest serial Excel shows as a date (9999-12-31 23:59:59).
const LAST_SERIAL: f64 = 2_958_465.999_999;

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

/// The serial of an ISO 8601 date, time or both (`2026-12-31`,
/// `2026-12-31T18:30:00.5Z`, `T18:30:00`), as `t="d"` cells hold them.
pub fn serial(iso: &str, date1904: bool) -> Option<f64> {
    let iso = iso.trim().trim_end_matches('Z');
    let (date, time) = match iso.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None if iso.contains(':') => ("", Some(iso)),
        None => (iso, None),
    };
    let days = if date.is_empty() {
        0
    } else {
        let mut parts = date.splitn(3, '-');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: i64 = parts.next()?.parse().ok()?;
        let day: i64 = parts.next()?.parse().ok()?;
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(1..=9999).contains(&year) {
            return None;
        }
        // Days since 1970-01-01, then since 1899-12-30.
        let y = year - i64::from(month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468 + 25_569;
        if date1904 {
            days - 1462
        } else if days < 61 {
            // Before Excel's fake 1900-02-29.
            days - 1
        } else {
            days
        }
    };
    let seconds = match time {
        None => 0.0,
        Some(t) => {
            let mut parts = t.splitn(3, ':');
            let h: f64 = parts.next()?.parse().ok()?;
            let m: f64 = parts.next().map_or(Some(0.0), |v| v.parse().ok())?;
            let s: f64 = parts.next().map_or(Some(0.0), |v| v.parse().ok())?;
            if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&m) || !(0.0..61.0).contains(&s) {
                return None;
            }
            h * 3600.0 + m * 60.0 + s
        }
    };
    (days >= 0).then(|| days as f64 + seconds / 86_400.0)
}

/// A serial through date tokens. Negative values fill the cell with `#`,
/// except in an elapsed-time format, which shows them with a minus sign.
pub(super) fn date(value: f64, tokens: &[Token], date1904: bool) -> String {
    let elapsed = tokens
        .iter()
        .any(|t| matches!(t, Token::Date(p) if p.is_elapsed()));
    if value < 0.0 && elapsed && -value <= LAST_SERIAL {
        return format!("-{}", date(-value, tokens, date1904));
    }
    if !(0.0..=LAST_SERIAL).contains(&value) {
        return "########".to_string();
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
        .any(|t| matches!(t, Token::Date(DatePart::AmPm { .. })));
    let weekday = (days + if date1904 { 5 } else { 6 }).rem_euclid(7) as usize;
    let month_name = MONTHS[month as usize - 1];
    let mut out = String::new();
    for token in tokens {
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Date(part) => match *part {
                DatePart::Year(n) if n <= 2 => out.push_str(&format!("{:02}", year % 100)),
                DatePart::Year(_) => out.push_str(&format!("{year:04}")),
                DatePart::Month(1) => out.push_str(&month.to_string()),
                DatePart::Month(2) => out.push_str(&format!("{month:02}")),
                DatePart::Month(3) => out.push_str(&month_name[..3]),
                DatePart::Month(5) => out.push_str(&month_name[..1]),
                DatePart::Month(_) => out.push_str(month_name),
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
                DatePart::AmPm { full, lower } => {
                    let text = match (hour < 12, full) {
                        (true, true) => "AM",
                        (false, true) => "PM",
                        (true, false) => "A",
                        (false, false) => "P",
                    };
                    if lower {
                        out.push_str(&text.to_ascii_lowercase());
                    } else {
                        out.push_str(text);
                    }
                }
                DatePart::ElapsedHours(n) => out.push_str(&pad(days * 24 + hour, n)),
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
    out
}

fn pad(value: i64, width: usize) -> String {
    format!("{value:0width$}", width = width.min(2))
}
