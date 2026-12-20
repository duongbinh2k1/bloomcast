//! Spread, ranks and order statistics, averages that count text, and the
//! criteria functions beyond `SUMIFS`.

use super::args::{Call, cells, number, ok};
use super::*;

/// The numbers of arguments, as `SUM` reads them: numbers in ranges, and
/// typed values that read as numbers.
pub(super) fn numbers(args: &[Arg]) -> Result<Vec<f64>, Value> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Arg::Scalar(Value::Empty) => {}
            Arg::Scalar(v) => out.push(to_number(v)?),
            Arg::Range(values, _) => {
                for v in values {
                    match v {
                        Value::Number(n) => out.push(*n),
                        Value::Error(e) => return Err(Value::Error(e)),
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(out)
}

/// `STDEV`, `STDEVP`, `VAR`, `VARP`, `AVEDEV`, `DEVSQ` (and the `.S`/`.P`
/// names).
pub(super) fn spread(name: &str, args: &[Arg]) -> Value {
    let xs = match numbers(args) {
        Ok(xs) => xs,
        Err(e) => return e,
    };
    let n = xs.len() as f64;
    let sample = matches!(name, "STDEV" | "STDEV.S" | "VAR" | "VAR.S");
    if xs.is_empty() || sample && xs.len() < 2 {
        return Value::Error("#DIV/0!");
    }
    let mean = sum(&xs) / n;
    let squares: Vec<f64> = xs.iter().map(|x| (x - mean).powi(2)).collect();
    let devsq = sum(&squares);
    number(match name {
        "DEVSQ" => devsq,
        "AVEDEV" => xs.iter().map(|x| (x - mean).abs()).sum::<f64>() / n,
        "STDEV" | "STDEV.S" => (devsq / (n - 1.0)).sqrt(),
        "VAR" | "VAR.S" => devsq / (n - 1.0),
        "STDEVP" | "STDEV.P" => (devsq / n).sqrt(),
        _ => devsq / n,
    })
}

/// Largest count `POISSON` sums terms up to.
const MAX_POISSON: f64 = 10_000.0;

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    Ok(Some(match c.name {
        "STDEV" | "STDEV.S" | "STDEVP" | "STDEV.P" | "VAR" | "VAR.S" | "VARP" | "VAR.P"
        | "AVEDEV" | "DEVSQ" => {
            let args = c.rest(0)?;
            spread(c.name, &args)
        }
        "LARGE" | "SMALL" => {
            c.count(2..=2)?;
            let values = c.arg(0)?;
            let mut xs = ok!(numbers(std::slice::from_ref(&values)));
            let k = ok!(c.num(1)?).ceil();
            if !(1.0..=xs.len() as f64).contains(&k) {
                return Ok(Some(Value::Error("#NUM!")));
            }
            xs.sort_by(f64::total_cmp);
            let i = k as usize - 1;
            Value::Number(if c.name == "SMALL" {
                xs[i]
            } else {
                xs[xs.len() - 1 - i]
            })
        }
        "RANK" | "RANK.EQ" => {
            c.count(2..=3)?;
            let x = ok!(c.num(0)?);
            let values = c.arg(1)?;
            let xs = ok!(numbers(std::slice::from_ref(&values)));
            let ascending = ok!(c.num_or(2, 0.0)?) != 0.0;
            if !xs.contains(&x) {
                return Ok(Some(Value::Error("#N/A")));
            }
            let before = xs
                .iter()
                .filter(|&&y| if ascending { y < x } else { y > x })
                .count();
            Value::Number(before as f64 + 1.0)
        }
        "MODE" | "MODE.SNGL" => {
            let args = c.rest(0)?;
            let xs = ok!(numbers(&args));
            let mut best: Option<(f64, usize)> = None;
            for &x in &xs {
                let n = xs.iter().filter(|&&y| y == x).count();
                if n > 1 && best.is_none_or(|(_, m)| n > m) {
                    best = Some((x, n));
                }
            }
            best.map_or(Value::Error("#N/A"), |(x, _)| Value::Number(x))
        }
        "MAXA" | "MINA" | "AVERAGEA" => {
            let args = c.rest(0)?;
            let mut xs = Vec::new();
            for arg in &args {
                match arg {
                    Arg::Scalar(Value::Empty) => {}
                    Arg::Scalar(v) => xs.push(ok!(to_number(v))),
                    Arg::Range(values, _) => {
                        for v in values {
                            match v {
                                Value::Number(n) => xs.push(*n),
                                Value::Bool(b) => xs.push(f64::from(u8::from(*b))),
                                Value::Text(_) => xs.push(0.0),
                                Value::Error(e) => return Ok(Some(Value::Error(e))),
                                Value::Empty => {}
                            }
                        }
                    }
                }
            }
            match c.name {
                "AVERAGEA" if xs.is_empty() => Value::Error("#DIV/0!"),
                "AVERAGEA" => Value::Number(sum(&xs) / xs.len() as f64),
                "MAXA" => Value::Number(xs.into_iter().reduce(f64::max).unwrap_or(0.0)),
                _ => Value::Number(xs.into_iter().reduce(f64::min).unwrap_or(0.0)),
            }
        }
        "AVERAGEIFS" | "MAXIFS" | "MINIFS" => {
            if c.len() < 3 || c.len().is_multiple_of(2) {
                return Err(Unsupported(format!("{} arguments", c.name)));
            }
            let (values, _) = cells(c.arg(0)?);
            let mut tests = Vec::new();
            for i in (1..c.len()).step_by(2) {
                let (range, _) = cells(c.arg(i)?);
                let criterion = c.scalar(i + 1)?;
                tests.push((range, Criterion::new(&criterion)));
            }
            let picked: Vec<f64> = values
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    tests
                        .iter()
                        .all(|(range, t)| range.get(*i).is_some_and(|v| t.matches(v)))
                })
                .filter_map(|(_, v)| match v {
                    Value::Number(n) => Some(*n),
                    _ => None,
                })
                .collect();
            match c.name {
                "AVERAGEIFS" if picked.is_empty() => Value::Error("#DIV/0!"),
                "AVERAGEIFS" => Value::Number(sum(&picked) / picked.len() as f64),
                "MAXIFS" => Value::Number(picked.into_iter().reduce(f64::max).unwrap_or(0.0)),
                _ => Value::Number(picked.into_iter().reduce(f64::min).unwrap_or(0.0)),
            }
        }
        "POISSON" | "POISSON.DIST" => {
            c.count(3..=3)?;
            let x = ok!(c.num(0)?).trunc();
            let mean = ok!(c.num(1)?);
            let cumulative = ok!(c.bool_or(2, false)?);
            if x < 0.0 || mean < 0.0 {
                return Ok(Some(Value::Error("#NUM!")));
            }
            if x > MAX_POISSON {
                return Err(Unsupported("POISSON of a large number".to_string()));
            }
            let pmf = |k: f64| {
                let log_fact: f64 = (1..=k as u64).map(|i| (i as f64).ln()).sum();
                (k * mean.ln() - mean - log_fact).exp()
            };
            number(if mean == 0.0 {
                if x == 0.0 || cumulative { 1.0 } else { 0.0 }
            } else if cumulative {
                (0..=x as u64).map(|k| pmf(k as f64)).sum()
            } else {
                pmf(x)
            })
        }
        _ => return Ok(None),
    }))
}
