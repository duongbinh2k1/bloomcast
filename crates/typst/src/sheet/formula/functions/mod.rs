//! The worksheet functions the evaluator knows: the common ones here,
//! the rest by kind in the submodules.

use super::*;

mod args;
mod date;
mod finance;
mod lookup;
mod math;
mod stats;
mod text;

use args::Call;

impl<B: Book> Evaluator<'_, B> {
    pub(super) fn call(
        &mut self,
        name: &str,
        args: &[Expr],
        sheet: usize,
        at: (u32, u32),
    ) -> Res<Value> {
        let count = |n: std::ops::RangeInclusive<usize>| {
            if n.contains(&args.len()) {
                Ok(())
            } else {
                Err(Unsupported(format!("{name} with {} arguments", args.len())))
            }
        };
        macro_rules! num {
            ($i:expr) => {
                match to_number(&self.scalar(&args[$i], sheet, at)?) {
                    Ok(n) => n,
                    Err(e) => return Ok(e),
                }
            };
        }
        macro_rules! text {
            ($i:expr) => {
                match to_text(&self.scalar(&args[$i], sheet, at)?) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                }
            };
        }
        Ok(match name {
            "SUM" | "PRODUCT" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "MEDIAN" => {
                let args = self.values(args, sheet, at)?;
                aggregate(name, &args)
            }
            "COUNTBLANK" => {
                let args = self.values(args, sheet, at)?;
                let n = flat(&args)
                    .filter(|v| matches!(v, Value::Empty) || *v == &Value::Text(String::new()))
                    .count();
                Value::Number(n as f64)
            }
            "SUBTOTAL" => {
                count(2..=255)?;
                let code = num!(0) as i64;
                let kind = code % 100;
                let rest = self.subtotal_values(&args[1..], sheet, at, code > 100)?;
                let f = match kind {
                    1 => "AVERAGE",
                    2 => "COUNT",
                    3 => "COUNTA",
                    4 => "MAX",
                    5 => "MIN",
                    6 => "PRODUCT",
                    7 => return Ok(stats::spread("STDEV", &rest)),
                    8 => return Ok(stats::spread("STDEVP", &rest)),
                    9 => "SUM",
                    10 => return Ok(stats::spread("VAR", &rest)),
                    11 => return Ok(stats::spread("VARP", &rest)),
                    _ => return Err(Unsupported(format!("SUBTOTAL({kind})"))),
                };
                aggregate(f, &rest)
            }
            "SUMPRODUCT" => {
                let args = self.values(args, sheet, at)?;
                let arrays: Vec<Vec<Value>> = args
                    .into_iter()
                    .map(|a| match a {
                        Arg::Range(v, _) => v,
                        Arg::Scalar(v) => vec![v],
                    })
                    .collect();
                let len = arrays.first().map_or(0, Vec::len);
                if arrays.iter().any(|a| a.len() != len) {
                    return Ok(Value::Error("#VALUE!"));
                }
                let mut total = 0.0;
                for i in 0..len {
                    let mut p = 1.0;
                    for a in &arrays {
                        p *= match &a[i] {
                            Value::Number(n) => *n,
                            Value::Error(e) => return Ok(Value::Error(e)),
                            _ => 0.0,
                        };
                    }
                    total += p;
                }
                Value::Number(total)
            }
            "SUMIF" | "COUNTIF" | "AVERAGEIF" => {
                count(2..=3)?;
                let range = self.arg(&args[0], sheet, at)?;
                let criterion = self.scalar(&args[1], sheet, at)?;
                let summed = if args.len() == 3 {
                    Some(self.arg(&args[2], sheet, at)?)
                } else {
                    None
                };
                let test = Criterion::new(&criterion);
                let cells: Vec<Value> = flat(std::slice::from_ref(&range)).cloned().collect();
                let sums: Vec<Value> = match &summed {
                    Some(a) => flat(std::slice::from_ref(a)).cloned().collect(),
                    None => cells.clone(),
                };
                let mut total = 0.0;
                let mut n = 0;
                for (i, v) in cells.iter().enumerate() {
                    if test.matches(v) {
                        n += 1;
                        if let Some(Value::Number(x)) = sums.get(i) {
                            total += x;
                        }
                    }
                }
                match name {
                    "COUNTIF" => Value::Number(f64::from(n)),
                    "SUMIF" => Value::Number(total),
                    _ if n == 0 => Value::Error("#DIV/0!"),
                    _ => Value::Number(total / f64::from(n)),
                }
            }
            "SUMIFS" | "COUNTIFS" => {
                let (sum_range, pairs) = if name == "SUMIFS" {
                    (Some(&args[0]), &args[1..])
                } else {
                    (None, args)
                };
                if pairs.is_empty() || pairs.len() % 2 != 0 {
                    return Err(Unsupported(format!("{name} arguments")));
                }
                let mut tests = Vec::new();
                for pair in pairs.chunks(2) {
                    let range = self.arg(&pair[0], sheet, at)?;
                    let crit = self.scalar(&pair[1], sheet, at)?;
                    tests.push((
                        flat(std::slice::from_ref(&range))
                            .cloned()
                            .collect::<Vec<_>>(),
                        Criterion::new(&crit),
                    ));
                }
                let sums: Option<Vec<Value>> = match sum_range {
                    Some(e) => {
                        let a = self.arg(e, sheet, at)?;
                        Some(flat(std::slice::from_ref(&a)).cloned().collect())
                    }
                    None => None,
                };
                let len = tests[0].0.len();
                let mut total = 0.0;
                let mut n = 0;
                for i in 0..len {
                    if tests
                        .iter()
                        .all(|(cells, t)| cells.get(i).is_some_and(|v| t.matches(v)))
                    {
                        n += 1;
                        if let Some(Value::Number(x)) = sums.as_ref().and_then(|s| s.get(i)) {
                            total += x;
                        }
                    }
                }
                Value::Number(if name == "SUMIFS" {
                    total
                } else {
                    f64::from(n)
                })
            }
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                count(1..=2)?;
                let x = num!(0);
                let digits = if args.len() == 2 {
                    num!(1).trunc()
                } else {
                    0.0
                };
                Value::Number(round(x, digits as i32, name))
            }
            "INT" => {
                count(1..=1)?;
                Value::Number(num!(0).floor())
            }
            "TRUNC" => {
                count(1..=2)?;
                let x = num!(0);
                let digits = if args.len() == 2 {
                    num!(1).trunc()
                } else {
                    0.0
                };
                Value::Number(round(x, digits as i32, "ROUNDDOWN"))
            }
            "ABS" => {
                count(1..=1)?;
                Value::Number(num!(0).abs())
            }
            "SIGN" => {
                count(1..=1)?;
                let x = num!(0);
                Value::Number(if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    0.0
                })
            }
            "SQRT" => {
                count(1..=1)?;
                let x = num!(0);
                if x < 0.0 {
                    Value::Error("#NUM!")
                } else {
                    Value::Number(x.sqrt())
                }
            }
            "POWER" => {
                count(2..=2)?;
                binary(Op::Pow, &Value::Number(num!(0)), &Value::Number(num!(1)))
            }
            "MOD" => {
                count(2..=2)?;
                let (x, d) = (num!(0), num!(1));
                if d == 0.0 {
                    Value::Error("#DIV/0!")
                } else {
                    Value::Number(x - d * (x / d).floor())
                }
            }
            "CEILING" | "FLOOR" | "MROUND" => {
                count(1..=2)?;
                let x = num!(0);
                let step = if args.len() == 2 { num!(1) } else { 1.0 };
                if step == 0.0 {
                    Value::Number(0.0)
                } else {
                    let q = x / step;
                    let q = match name {
                        "CEILING" => q.ceil(),
                        "FLOOR" => q.floor(),
                        _ => q.round(),
                    };
                    Value::Number(q * step)
                }
            }
            "PI" => Value::Number(std::f64::consts::PI),
            "IF" => {
                count(1..=3)?;
                let test = self.scalar(&args[0], sheet, at)?;
                let truth = match to_bool(&test) {
                    Ok(b) => b,
                    Err(e) => return Ok(e),
                };
                match (truth, args.get(1), args.get(2)) {
                    (true, Some(e), _) => self.scalar(e, sheet, at)?,
                    (true, None, _) => Value::Bool(true),
                    (false, _, Some(e)) => self.scalar(e, sheet, at)?,
                    (false, _, None) => Value::Bool(false),
                }
            }
            "IFERROR" | "IFNA" => {
                count(2..=2)?;
                let v = self.scalar(&args[0], sheet, at)?;
                match v {
                    Value::Error(e) if name == "IFERROR" || e == "#N/A" => {
                        self.scalar(&args[1], sheet, at)?
                    }
                    v => v,
                }
            }
            "AND" | "OR" => {
                let args = self.values(args, sheet, at)?;
                let mut result = name == "AND";
                for v in flat(&args) {
                    let b = match v {
                        Value::Error(e) => return Ok(Value::Error(e)),
                        Value::Bool(b) => *b,
                        Value::Number(n) => *n != 0.0,
                        _ => continue,
                    };
                    if name == "AND" {
                        result &= b;
                    } else {
                        result |= b;
                    }
                }
                Value::Bool(result)
            }
            "NOT" => {
                count(1..=1)?;
                match to_bool(&self.scalar(&args[0], sheet, at)?) {
                    Ok(b) => Value::Bool(!b),
                    Err(e) => e,
                }
            }
            "TRUE" => Value::Bool(true),
            "FALSE" => Value::Bool(false),
            "CONCATENATE" | "CONCAT" => {
                let args = self.values(args, sheet, at)?;
                let mut out = String::new();
                for v in flat(&args) {
                    match to_text(v) {
                        Ok(s) => out.push_str(&s),
                        Err(e) => return Ok(e),
                    }
                }
                Value::Text(out)
            }
            "TEXTJOIN" => {
                count(3..=255)?;
                let sep = text!(0);
                let skip = match to_bool(&self.scalar(&args[1], sheet, at)?) {
                    Ok(b) => b,
                    Err(e) => return Ok(e),
                };
                let rest = self.values(&args[2..], sheet, at)?;
                let mut parts = Vec::new();
                for v in flat(&rest) {
                    let s = match to_text(v) {
                        Ok(s) => s,
                        Err(e) => return Ok(e),
                    };
                    if !(skip && s.is_empty()) {
                        parts.push(s);
                    }
                }
                Value::Text(parts.join(&sep))
            }
            "LEN" => {
                count(1..=1)?;
                Value::Number(text!(0).chars().count() as f64)
            }
            "UPPER" => {
                count(1..=1)?;
                Value::Text(text!(0).to_uppercase())
            }
            "LOWER" => {
                count(1..=1)?;
                Value::Text(text!(0).to_lowercase())
            }
            "PROPER" => {
                count(1..=1)?;
                let mut out = String::new();
                let mut start = true;
                for c in text!(0).chars() {
                    if c.is_alphabetic() {
                        if start {
                            out.extend(c.to_uppercase());
                        } else {
                            out.extend(c.to_lowercase());
                        }
                        start = false;
                    } else {
                        out.push(c);
                        start = true;
                    }
                }
                Value::Text(out)
            }
            "TRIM" => {
                count(1..=1)?;
                Value::Text(
                    text!(0)
                        .split(' ')
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            }
            "LEFT" | "RIGHT" => {
                count(1..=2)?;
                let s = text!(0);
                let n = if args.len() == 2 { num!(1) } else { 1.0 };
                if n < 0.0 {
                    return Ok(Value::Error("#VALUE!"));
                }
                let chars: Vec<char> = s.chars().collect();
                let n = (n as usize).min(chars.len());
                Value::Text(if name == "LEFT" {
                    chars[..n].iter().collect()
                } else {
                    chars[chars.len() - n..].iter().collect()
                })
            }
            "MID" => {
                count(3..=3)?;
                let s = text!(0);
                let (start, n) = (num!(1), num!(2));
                if !(start >= 1.0 && n >= 0.0) {
                    return Ok(Value::Error("#VALUE!"));
                }
                Value::Text(
                    s.chars()
                        .skip(start as usize - 1)
                        .take(n as usize)
                        .collect(),
                )
            }
            "REPT" => {
                count(2..=2)?;
                let s = text!(0);
                let n = num!(1);
                if !(0.0..=32767.0).contains(&n) || s.len() * n as usize > 32767 {
                    return Ok(Value::Error("#VALUE!"));
                }
                Value::Text(s.repeat(n as usize))
            }
            "TEXT" => {
                count(2..=2)?;
                let v = self.scalar(&args[0], sheet, at)?;
                let code = text!(1);
                match v {
                    Value::Error(e) => Value::Error(e),
                    Value::Bool(b) => Value::Text(if b { "TRUE" } else { "FALSE" }.to_string()),
                    Value::Text(s) if to_number(&Value::Text(s.clone())).is_err() => {
                        Value::Text(numfmt::text(&s, &code).text)
                    }
                    v => {
                        let n = match to_number(&v) {
                            Ok(n) => n,
                            Err(e) => return Ok(e),
                        };
                        let shown = numfmt::number(n, &code, self.book.date1904())
                            .map_err(|_| Unsupported(format!("TEXT format {code}")))?;
                        Value::Text(shown.text)
                    }
                }
            }
            "VALUE" => {
                count(1..=1)?;
                match to_number(&Value::Text(text!(0))) {
                    Ok(n) => Value::Number(n),
                    Err(e) => e,
                }
            }
            "N" => {
                count(1..=1)?;
                match self.scalar(&args[0], sheet, at)? {
                    Value::Number(n) => Value::Number(n),
                    Value::Bool(b) => Value::Number(f64::from(u8::from(b))),
                    Value::Error(e) => Value::Error(e),
                    _ => Value::Number(0.0),
                }
            }
            "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISLOGICAL" => {
                count(1..=1)?;
                let v = self.scalar(&args[0], sheet, at)?;
                Value::Bool(match name {
                    "ISBLANK" => matches!(v, Value::Empty),
                    "ISNUMBER" => matches!(v, Value::Number(_)),
                    "ISTEXT" => matches!(v, Value::Text(_)),
                    "ISERROR" => matches!(v, Value::Error(_)),
                    "ISNA" => v == Value::Error("#N/A"),
                    _ => matches!(v, Value::Bool(_)),
                })
            }
            "CHOOSE" => {
                count(2..=255)?;
                let i = num!(0) as usize;
                match args.get(i) {
                    Some(e) if i >= 1 => self.scalar(e, sheet, at)?,
                    _ => Value::Error("#VALUE!"),
                }
            }
            "ROW" | "COLUMN" => {
                count(0..=1)?;
                let (row, col) = match args.first() {
                    None => at,
                    Some(e) => match self.target(e, sheet, at)? {
                        Target::Area(area) => (area.rows.0, area.cols.0),
                        Target::Value(Arg::Scalar(Value::Error(e))) => return Ok(Value::Error(e)),
                        Target::Value(_) => return Ok(Value::Error("#VALUE!")),
                    },
                };
                Value::Number(f64::from(if name == "ROW" { row } else { col }) + 1.0)
            }
            "INDEX" => {
                count(2..=3)?;
                let range = self.arg(&args[0], sheet, at)?;
                let row = num!(1).trunc();
                let col = if args.len() == 3 {
                    num!(2).trunc()
                } else {
                    0.0
                };
                if !(row >= 0.0 && col >= 0.0) {
                    return Ok(Value::Error("#VALUE!"));
                }
                let (row, col) = (row as usize, col as usize);
                match range {
                    Arg::Range(values, cols) => {
                        let rows = values.len().checked_div(cols).unwrap_or(0);
                        let (r, c) = if cols == 1 || rows == 1 && col == 0 {
                            if cols == 1 { (row, 1) } else { (1, row) }
                        } else {
                            (row, col)
                        };
                        if r == 0 || c == 0 {
                            // A whole row or column: an array result.
                            return Err(Unsupported("INDEX of a whole row or column".into()));
                        }
                        if r > rows || c > cols {
                            Value::Error("#REF!")
                        } else {
                            values[(r - 1) * cols + c - 1].clone()
                        }
                    }
                    Arg::Scalar(v) if row <= 1 && col <= 1 => v,
                    Arg::Scalar(_) => Value::Error("#REF!"),
                }
            }
            "MATCH" => {
                count(2..=3)?;
                let wanted = self.scalar(&args[0], sheet, at)?;
                let range = self.arg(&args[1], sheet, at)?;
                let kind = if args.len() == 3 { num!(2) } else { 1.0 };
                let cells: Vec<Value> = flat(std::slice::from_ref(&range)).cloned().collect();
                lookup_position(&wanted, &cells, kind)
                    .map_or(Value::Error("#N/A"), |i| Value::Number(i as f64 + 1.0))
            }
            "VLOOKUP" | "HLOOKUP" => {
                count(3..=4)?;
                let wanted = self.scalar(&args[0], sheet, at)?;
                let Arg::Range(values, cols) = self.arg(&args[1], sheet, at)? else {
                    return Ok(Value::Error("#N/A"));
                };
                let index = num!(2) as usize;
                let approximate = match args.get(3) {
                    Some(e) => match to_bool(&self.scalar(e, sheet, at)?) {
                        Ok(b) => b,
                        Err(e) => return Ok(e),
                    },
                    None => true,
                };
                let rows = values.len().checked_div(cols).unwrap_or(0);
                let vertical = name == "VLOOKUP";
                let (keys, span): (Vec<Value>, usize) = if vertical {
                    ((0..rows).map(|r| values[r * cols].clone()).collect(), cols)
                } else {
                    (values[..cols].to_vec(), rows)
                };
                if index == 0 || index > span {
                    return Ok(Value::Error("#REF!"));
                }
                let kind = if approximate { 1.0 } else { 0.0 };
                match lookup_position(&wanted, &keys, kind) {
                    None => Value::Error("#N/A"),
                    Some(i) if vertical => values[i * cols + index - 1].clone(),
                    Some(i) => values[(index - 1) * cols + i].clone(),
                }
            }
            "DATE" => {
                count(3..=3)?;
                let (y, m, d) = (num!(0).trunc(), num!(1).trunc(), num!(2).trunc());
                // Excel takes years 0–9999; months and days may run over,
                // bounded here so the serial arithmetic cannot overflow.
                let bounded = |v: f64| v.abs() <= MAX_DATE_PART;
                if !((0.0..=9999.0).contains(&y) && bounded(m) && bounded(d)) {
                    return Ok(Value::Error("#NUM!"));
                }
                let n = serial(y as i64, m as i64, d as i64, self.book.date1904());
                if n < 0.0 {
                    Value::Error("#NUM!")
                } else {
                    Value::Number(n)
                }
            }
            "YEAR" | "MONTH" | "DAY" | "WEEKDAY" => {
                count(1..=2)?;
                let n = num!(0);
                if n < 0.0 {
                    return Ok(Value::Error("#NUM!"));
                }
                let days = n.floor() as i64;
                let (y, m, d) = numfmt::civil(days, self.book.date1904());
                Value::Number(match name {
                    "YEAR" => y as f64,
                    "MONTH" => f64::from(m),
                    "DAY" => f64::from(d),
                    _ => {
                        let offset = if self.book.date1904() { 5 } else { 6 };
                        ((days + offset).rem_euclid(7) + 1) as f64
                    }
                })
            }
            other => {
                let mut call = Call::new(self, other, args, sheet, at);
                for kind in [
                    math::call,
                    stats::call,
                    text::call,
                    date::call,
                    lookup::call,
                    finance::call,
                ] {
                    if let Some(value) = kind(&mut call)? {
                        return Ok(value);
                    }
                }
                return Err(Unsupported(format!("function {other}")));
            }
        })
    }
}

impl<B: Book> Evaluator<'_, B> {
    /// `SUBTOTAL`'s values: cells holding another `SUBTOTAL` are left out,
    /// and so are rows a filter hides (every hidden row for 101–111).
    fn subtotal_values(
        &mut self,
        args: &[Expr],
        sheet: usize,
        at: (u32, u32),
        skip_hidden: bool,
    ) -> Res<Vec<Arg>> {
        let mut out = Vec::new();
        for expr in args {
            let area = match self.target(expr, sheet, at)? {
                Target::Area(area) => area,
                Target::Value(arg) => {
                    out.push(arg);
                    continue;
                }
            };
            area.check_size()?;
            let mut values = Vec::new();
            for s in area.sheets.0..=area.sheets.1 {
                for row in area.rows.0..=area.rows.1 {
                    match self.book.row_state(s, row) {
                        RowState::Filtered => continue,
                        RowState::Hidden if skip_hidden => continue,
                        _ => {}
                    }
                    for col in area.cols.0..=area.cols.1 {
                        if self.book.formula(s, row, col).is_some_and(has_subtotal) {
                            continue;
                        }
                        values.push(self.cell(s, row, col)?);
                    }
                }
            }
            out.push(Arg::Range(values, 1));
        }
        Ok(out)
    }
}

/// Whether a formula calls `SUBTOTAL` (or `AGGREGATE`).
fn has_subtotal(expr: &Expr) -> bool {
    match expr {
        Expr::Call(name, args) => {
            matches!(name.as_str(), "SUBTOTAL" | "AGGREGATE") || args.iter().any(has_subtotal)
        }
        Expr::Neg(e) | Expr::Percent(e) => has_subtotal(e),
        Expr::Binary(_, a, b) => has_subtotal(a) || has_subtotal(b),
        Expr::Union(parts) => parts.iter().any(has_subtotal),
        _ => false,
    }
}

/// Largest month or day count `DATE` and `EDATE` take: ten thousand years
/// of days, more than any valid date can need.
pub(super) const MAX_DATE_PART: f64 = 3_660_000.0;

pub(super) fn serial(year: i64, month: i64, day: i64, date1904: bool) -> f64 {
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

pub(super) fn lookup_position(wanted: &Value, cells: &[Value], kind: f64) -> Option<usize> {
    if kind == 0.0 {
        let test = Criterion::Equal(wanted.clone());
        return cells.iter().position(|v| test.matches(v));
    }
    // Sorted lookup: the last value not past the wanted one.
    let mut found = None;
    for (i, v) in cells.iter().enumerate() {
        if matches!(v, Value::Empty) {
            continue;
        }
        let order = compare(v, wanted);
        let ok = if kind > 0.0 {
            order != std::cmp::Ordering::Greater
        } else {
            order != std::cmp::Ordering::Less
        };
        if ok {
            found = Some(i);
        } else {
            break;
        }
    }
    found
}

pub(super) fn flat(args: &[Arg]) -> impl Iterator<Item = &Value> {
    args.iter().flat_map(|a| match a {
        Arg::Scalar(v) => std::slice::from_ref(v).iter(),
        Arg::Range(values, _) => values.iter(),
    })
}

pub(super) fn aggregate(name: &str, args: &[Arg]) -> Value {
    let mut numbers = Vec::new();
    let mut counta = 0usize;
    for arg in args {
        match arg {
            Arg::Scalar(v) => {
                if !matches!(v, Value::Empty) {
                    counta += 1;
                }
                match v {
                    Value::Error(e) if name != "COUNT" && name != "COUNTA" => {
                        return Value::Error(e);
                    }
                    Value::Empty => {}
                    // Values typed as arguments count, text that reads as a number too.
                    v => {
                        if let Ok(n) = to_number(v) {
                            numbers.push(n);
                        } else if name != "COUNT" && name != "COUNTA" {
                            return Value::Error("#VALUE!");
                        }
                    }
                }
            }
            Arg::Range(values, _) => {
                for v in values {
                    match v {
                        Value::Number(n) => numbers.push(*n),
                        Value::Error(e) if name != "COUNT" && name != "COUNTA" => {
                            return Value::Error(e);
                        }
                        _ => {}
                    }
                    if !matches!(v, Value::Empty) {
                        counta += 1;
                    }
                }
            }
        }
    }
    match name {
        "SUM" => Value::Number(sum(&numbers)),
        "PRODUCT" => Value::Number(if numbers.is_empty() {
            0.0
        } else {
            numbers.iter().product()
        }),
        "AVERAGE" if numbers.is_empty() => Value::Error("#DIV/0!"),
        "AVERAGE" => Value::Number(sum(&numbers) / numbers.len() as f64),
        "MIN" => Value::Number(numbers.iter().copied().reduce(f64::min).unwrap_or(0.0)),
        "MAX" => Value::Number(numbers.iter().copied().reduce(f64::max).unwrap_or(0.0)),
        "COUNT" => Value::Number(numbers.len() as f64),
        "COUNTA" => Value::Number(counta as f64),
        "MEDIAN" if numbers.is_empty() => Value::Error("#NUM!"),
        _ => {
            numbers.sort_by(f64::total_cmp);
            let n = numbers.len();
            Value::Number(if n % 2 == 1 {
                numbers[n / 2]
            } else {
                (numbers[n / 2 - 1] + numbers[n / 2]) / 2.0
            })
        }
    }
}
