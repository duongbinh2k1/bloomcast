//! Date and time functions: today, month arithmetic, working days, and
//! differences between dates.

use super::args::{Call, cells, number, ok};
use super::*;

/// The last serial number Excel shows as a date (9999-12-31).
const LAST_DATE: f64 = 2_958_465.0;

/// Year, month and day of a serial number.
fn ymd(serial: f64, date1904: bool) -> (i64, i64, i64) {
    let (y, m, d) = numfmt::civil(serial.floor() as i64, date1904);
    (y, i64::from(m), i64::from(d))
}

/// Day of the week, 0 for Sunday.
fn weekday(serial: i64, date1904: bool) -> i64 {
    let offset = if date1904 { 5 } else { 6 };
    (serial + offset).rem_euclid(7)
}

fn days_in_month(y: i64, m: i64, date1904: bool) -> i64 {
    (serial(y, m + 1, 1, date1904) - serial(y, m, 1, date1904)) as i64
}

/// A date argument: `#NUM!` outside the dates Excel shows.
fn date_arg(n: f64) -> Result<f64, Value> {
    if (0.0..=LAST_DATE).contains(&n) {
        Ok(n.floor())
    } else {
        Err(Value::Error("#NUM!"))
    }
}

/// The serial numbers of holidays.
fn holidays(arg: Option<Arg>) -> Result<Vec<i64>, Value> {
    let Some(arg) = arg else {
        return Ok(Vec::new());
    };
    let (values, _) = cells(arg);
    let mut out = Vec::new();
    for v in values {
        match v {
            Value::Empty => {}
            v => out.push(to_number(&v)?.floor() as i64),
        }
    }
    // Sorted for `binary_search`: date ranges can hold millions of days.
    out.sort_unstable();
    Ok(out)
}

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    let date1904 = c.date1904();
    Ok(Some(match c.name {
        "TODAY" => {
            c.count(0..=0)?;
            Value::Number(c.ev.book.now().floor())
        }
        "NOW" => {
            c.count(0..=0)?;
            Value::Number(c.ev.book.now())
        }
        "EDATE" | "EOMONTH" => {
            c.count(2..=2)?;
            let start = ok!(date_arg(ok!(c.num(0)?)));
            let months = ok!(c.num(1)?).trunc();
            if months.abs() > MAX_DATE_PART {
                return Ok(Some(Value::Error("#NUM!")));
            }
            let months = months as i64;
            let (y, m, d) = ymd(start, date1904);
            let m = m + months;
            let result = if c.name == "EDATE" {
                serial(y, m, d.min(days_in_month(y, m, date1904)), date1904)
            } else {
                serial(y, m + 1, 1, date1904) - 1.0
            };
            if (0.0..=LAST_DATE).contains(&result) {
                Value::Number(result)
            } else {
                Value::Error("#NUM!")
            }
        }
        "WORKDAY" => {
            c.count(2..=3)?;
            let start = ok!(date_arg(ok!(c.num(0)?))) as i64;
            let days = ok!(c.num(1)?).trunc();
            let off = if c.missing(2) { None } else { Some(c.arg(2)?) };
            let off = ok!(holidays(off));
            if days.abs() > LAST_DATE {
                return Ok(Some(Value::Error("#NUM!")));
            }
            let step = if days < 0.0 { -1 } else { 1 };
            let (mut day, mut left) = (start, days.abs() as i64);
            while left > 0 {
                day += step;
                if !(0..=LAST_DATE as i64).contains(&day) {
                    return Ok(Some(Value::Error("#NUM!")));
                }
                if !matches!(weekday(day, date1904), 0 | 6) && off.binary_search(&day).is_err() {
                    left -= 1;
                }
            }
            Value::Number(day as f64)
        }
        "NETWORKDAYS" => {
            c.count(2..=3)?;
            let start = ok!(date_arg(ok!(c.num(0)?))) as i64;
            let end = ok!(date_arg(ok!(c.num(1)?))) as i64;
            let off = if c.missing(2) { None } else { Some(c.arg(2)?) };
            let off = ok!(holidays(off));
            let (lo, hi) = (start.min(end), start.max(end));
            let n = (lo..=hi)
                .filter(|d| {
                    !matches!(weekday(*d, date1904), 0 | 6) && off.binary_search(d).is_err()
                })
                .count() as f64;
            Value::Number(if end < start { -n } else { n })
        }
        "DAYS" => {
            c.count(2..=2)?;
            let end = ok!(date_arg(ok!(c.num(0)?)));
            let start = ok!(date_arg(ok!(c.num(1)?)));
            Value::Number(end - start)
        }
        "DAYS360" => {
            c.count(2..=3)?;
            let start = ok!(date_arg(ok!(c.num(0)?)));
            let end = ok!(date_arg(ok!(c.num(1)?)));
            let european = ok!(c.bool_or(2, false)?);
            let (y1, m1, mut d1) = ymd(start, date1904);
            let (y2, m2, mut d2) = ymd(end, date1904);
            if european {
                d1 = d1.min(30);
                d2 = d2.min(30);
            } else {
                // The NASD method.
                if d1 == 31 || m1 == 2 && d1 == days_in_month(y1, 2, date1904) {
                    d1 = 30;
                }
                if d2 == 31 && d1 == 30 {
                    d2 = 30;
                }
            }
            Value::Number(((y2 - y1) * 360 + (m2 - m1) * 30 + d2 - d1) as f64)
        }
        "DATEDIF" => {
            c.count(3..=3)?;
            let start = ok!(date_arg(ok!(c.num(0)?)));
            let end = ok!(date_arg(ok!(c.num(1)?)));
            let unit = ok!(c.text(2)?).to_uppercase();
            if start > end {
                return Ok(Some(Value::Error("#NUM!")));
            }
            let (y1, m1, d1) = ymd(start, date1904);
            let (y2, m2, d2) = ymd(end, date1904);
            let months = (y2 - y1) * 12 + m2 - m1 - i64::from(d2 < d1);
            let n = match unit.as_str() {
                "D" => end - start,
                "M" => months as f64,
                "Y" => (months / 12) as f64,
                "YM" => (months % 12) as f64,
                "MD" if d2 >= d1 => (d2 - d1) as f64,
                "MD" => end - serial(y2, m2 - 1, d1, date1904),
                "YD" => {
                    let mut from = serial(y2, m1, d1, date1904);
                    if from > end {
                        from = serial(y2 - 1, m1, d1, date1904);
                    }
                    end - from
                }
                _ => return Ok(Some(Value::Error("#NUM!"))),
            };
            Value::Number(n)
        }
        "HOUR" | "MINUTE" | "SECOND" => {
            c.count(1..=1)?;
            let n = ok!(c.num(0)?);
            if n < 0.0 {
                return Ok(Some(Value::Error("#NUM!")));
            }
            let seconds = ((n - n.floor()) * 86_400.0).round() as i64 % 86_400;
            Value::Number(match c.name {
                "HOUR" => seconds / 3600,
                "MINUTE" => seconds / 60 % 60,
                _ => seconds % 60,
            } as f64)
        }
        "TIME" => {
            c.count(3..=3)?;
            let h = ok!(c.num(0)?).trunc();
            let m = ok!(c.num(1)?).trunc();
            let s = ok!(c.num(2)?).trunc();
            let total = h * 3600.0 + m * 60.0 + s;
            if total < 0.0 {
                Value::Error("#NUM!")
            } else {
                number(total.rem_euclid(86_400.0) / 86_400.0)
            }
        }
        "WEEKNUM" => {
            c.count(1..=2)?;
            let day = ok!(date_arg(ok!(c.num(0)?)));
            let kind = ok!(c.num_or(1, 1.0)?);
            // Weeks start on Sunday (1) or Monday (2).
            let first = match kind as i64 {
                1 | 17 => 0,
                2 | 11 => 1,
                _ => return Err(Unsupported(format!("WEEKNUM type {kind}"))),
            };
            let (y, _, _) = ymd(day, date1904);
            let jan1 = serial(y, 1, 1, date1904) as i64;
            let lead = (weekday(jan1, date1904) - first).rem_euclid(7);
            Value::Number(((day as i64 - jan1 + lead) / 7 + 1) as f64)
        }
        _ => return Ok(None),
    }))
}

/// Largest month or day count `DATE` and `EDATE` take: ten thousand years
/// of days, more than any valid date can need.
pub(in super::super) const MAX_DATE_PART: f64 = 3_660_000.0;

pub(in super::super) fn serial(year: i64, month: i64, day: i64, date1904: bool) -> f64 {
    let year = if (0..1900).contains(&year) {
        year + 1900
    } else {
        year
    };
    let months = year * 12 + (month - 1);
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    // Days from civil (Howard Hinnant), then to Excel's epoch.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_unix = era * 146_097 + doe - 719_468 + (day - 1);
    let mut serial = days_since_unix + 25_569;
    if date1904 {
        serial -= 1462;
    } else if serial < 61 {
        // Before Excel's fake 1900-02-29.
        serial -= 1;
    }
    serial as f64
}
