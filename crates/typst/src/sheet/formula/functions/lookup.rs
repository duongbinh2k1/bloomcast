//! Lookups beyond `VLOOKUP`/`MATCH`/`INDEX`, and the size and address of
//! references.

use super::args::{Call, cells, ok};
use super::*;

/// `A1`-style column letters of a 0-based column.
fn column_letters(mut col: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push(char::from(b'A' + (col % 26) as u8));
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.iter().rev().collect()
}

/// A sheet name as a reference spells it: quoted unless it is a plain word.
fn sheet_prefix(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit());
    if plain {
        format!("{name}!")
    } else {
        format!("'{}'!", name.replace('\'', "''"))
    }
}

/// How `XLOOKUP`/`XMATCH` search their keys (`search_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Search {
    /// One by one, from the start or the end (1, -1).
    Linear { reverse: bool },
    /// By halves, over keys sorted ascending or descending (2, -2).
    Binary { descending: bool },
}

/// Where `XLOOKUP`/`XMATCH` find `wanted` among `keys`: `mode` 0 exact,
/// -1 exact or next smaller, 1 exact or next larger, 2 wildcards.
fn find(wanted: &Value, keys: &[Value], mode: i64, search: Search) -> Option<usize> {
    match search {
        Search::Binary { descending } if mode != 2 => bisect(wanted, keys, mode, descending),
        Search::Binary { .. } => scan(wanted, keys, mode, false),
        Search::Linear { reverse } => scan(wanted, keys, mode, reverse),
    }
}

/// A binary search as Excel makes it: halving whatever the keys hold, so
/// keys out of order give the key Excel finds, not the best one.
fn bisect(wanted: &Value, keys: &[Value], mode: i64, descending: bool) -> Option<usize> {
    use std::cmp::Ordering;
    let (mut lo, mut hi) = (0, keys.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let order = compare(&keys[mid], wanted);
        match if descending { order.reverse() } else { order } {
            Ordering::Equal => return Some(mid),
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
        }
    }
    // `lo` is where `wanted` would go: the next key along, or the one before.
    let (after, before) = ((lo < keys.len()).then_some(lo), lo.checked_sub(1));
    let (larger, smaller) = if descending {
        (before, after)
    } else {
        (after, before)
    };
    match mode {
        1 => larger,
        -1 => smaller,
        _ => None,
    }
}

/// A search key by key, from the start or the end.
fn scan(wanted: &Value, keys: &[Value], mode: i64, reverse: bool) -> Option<usize> {
    let order: Vec<usize> = if reverse {
        (0..keys.len()).rev().collect()
    } else {
        (0..keys.len()).collect()
    };
    let exact = |v: &Value| Criterion::Equal(wanted.clone()).matches(v);
    match mode {
        0 => order.into_iter().find(|&i| exact(&keys[i])),
        2 => {
            let pattern = match wanted {
                Value::Text(s) => Criterion::Pattern(s.to_lowercase(), false),
                v => Criterion::Equal(v.clone()),
            };
            order.into_iter().find(|&i| pattern.matches(&keys[i]))
        }
        _ => {
            if let Some(i) = order.iter().copied().find(|&i| exact(&keys[i])) {
                return Some(i);
            }
            let same_kind = |v: &Value| std::mem::discriminant(v) == std::mem::discriminant(wanted);
            let mut best: Option<usize> = None;
            for i in order {
                let v = &keys[i];
                let side = compare(v, wanted);
                let fits = same_kind(v)
                    && if mode < 0 {
                        side == std::cmp::Ordering::Less
                    } else {
                        side == std::cmp::Ordering::Greater
                    };
                let better = best.is_none_or(|b| {
                    let o = compare(v, &keys[b]);
                    if mode < 0 {
                        o == std::cmp::Ordering::Greater
                    } else {
                        o == std::cmp::Ordering::Less
                    }
                });
                if fits && better {
                    best = Some(i);
                }
            }
            best
        }
    }
}

/// How `XLOOKUP`/`XMATCH` search; None for a match or search mode they
/// do not have.
fn search_mode(mode: i64, search: i64) -> Option<Search> {
    if !(-1..=2).contains(&mode) {
        return None;
    }
    Some(match search {
        1 | -1 => Search::Linear {
            reverse: search < 0,
        },
        2 | -2 => Search::Binary {
            descending: search < 0,
        },
        _ => return None,
    })
}

/// `XLOOKUP`: the result in the row (or column) of the key found, a whole
/// row (or column) of a wider result array.
fn xlookup<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Arg> {
    c.count(3..=6)?;
    let wanted = c.scalar(0)?;
    let (keys, key_cols) = cells(c.arg(1)?);
    let mode = match c.num_or(4, 0.0)? {
        Ok(n) => n as i64,
        Err(e) => return Ok(Arg::Scalar(e)),
    };
    let search = match c.num_or(5, 1.0)? {
        Ok(n) => n as i64,
        Err(e) => return Ok(Arg::Scalar(e)),
    };
    let Some(search) = search_mode(mode, search) else {
        return Ok(Arg::Scalar(Value::Error("#VALUE!")));
    };
    let Some(i) = find(&wanted, &keys, mode, search) else {
        return Ok(Arg::Scalar(if c.missing(3) {
            Value::Error("#N/A")
        } else {
            c.scalar(3)?
        }));
    };
    let (results, cols) = cells(c.arg(2)?);
    let rows = results.len().checked_div(cols).unwrap_or(0);
    // Keys down a column take a row of results; keys along a row a column.
    let across = key_cols > 1;
    Ok(if !across && rows == keys.len() {
        Arg::Range(results[i * cols..(i + 1) * cols].to_vec(), cols)
    } else if across && cols == keys.len() {
        Arg::Range(
            (0..rows).map(|r| results[r * cols + i].clone()).collect(),
            1,
        )
    } else {
        Arg::Scalar(Value::Error("#VALUE!"))
    })
}

/// The functions here returning arrays.
pub(super) fn call_array<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Arg>> {
    Ok(match c.name {
        "XLOOKUP" => Some(xlookup(c)?),
        _ => None,
    })
}

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    Ok(Some(match c.name {
        "ROWS" | "COLUMNS" => {
            c.count(1..=1)?;
            let (rows, cols) = match c.target(0)? {
                Target::Area(area) => (area.height() as usize, area.width() as usize),
                Target::Value(Arg::Scalar(Value::Error(e))) => return Ok(Some(Value::Error(e))),
                Target::Value(arg) => shape(&arg),
            };
            Value::Number(if c.name == "ROWS" { rows } else { cols } as f64)
        }
        "ADDRESS" => {
            c.count(2..=5)?;
            let row = ok!(c.num(0)?).trunc();
            let col = ok!(c.num(1)?).trunc();
            let kind = ok!(c.num_or(2, 1.0)?) as i64;
            let a1 = ok!(c.bool_or(3, true)?);
            if !(1.0..=1_048_576.0).contains(&row)
                || !(1.0..=16_384.0).contains(&col)
                || !(1..=4).contains(&kind)
            {
                return Ok(Some(Value::Error("#VALUE!")));
            }
            let (abs_row, abs_col) = (kind <= 2, kind % 2 == 1);
            let (row, col) = (row as u32, col as u32);
            let mut text = if c.missing(4) {
                String::new()
            } else {
                sheet_prefix(&ok!(c.text(4)?))
            };
            if a1 {
                let dollar = |abs: bool| if abs { "$" } else { "" };
                text.push_str(&format!(
                    "{}{}{}{row}",
                    dollar(abs_col),
                    column_letters(col - 1),
                    dollar(abs_row)
                ));
            } else {
                let part = |abs: bool, n: u32| if abs { n.to_string() } else { format!("[{n}]") };
                text.push_str(&format!("R{}C{}", part(abs_row, row), part(abs_col, col)));
            }
            Value::Text(text)
        }
        "LOOKUP" => {
            c.count(2..=3)?;
            let wanted = c.scalar(0)?;
            let (values, cols) = cells(c.arg(1)?);
            let rows = values.len().checked_div(cols).unwrap_or(0);
            // A table: search its first column (or row when wider) and
            // return from the last.
            let (keys, results): (Vec<Value>, Vec<Value>) = if rows <= 1 || cols <= 1 {
                (values.clone(), values)
            } else if rows >= cols {
                (
                    (0..rows).map(|r| values[r * cols].clone()).collect(),
                    (0..rows)
                        .map(|r| values[r * cols + cols - 1].clone())
                        .collect(),
                )
            } else {
                (
                    values[..cols].to_vec(),
                    values[(rows - 1) * cols..].to_vec(),
                )
            };
            let results = if c.missing(2) {
                results
            } else {
                cells(c.arg(2)?).0
            };
            match lookup_position(&wanted, &keys, 1.0) {
                Some(i) => results.get(i).cloned().unwrap_or(Value::Error("#N/A")),
                None => Value::Error("#N/A"),
            }
        }
        "XMATCH" => {
            c.count(2..=4)?;
            let wanted = c.scalar(0)?;
            let (keys, _) = cells(c.arg(1)?);
            let mode = ok!(c.num_or(2, 0.0)?) as i64;
            let search = ok!(c.num_or(3, 1.0)?) as i64;
            match search_mode(mode, search) {
                None => Value::Error("#VALUE!"),
                Some(search) => find(&wanted, &keys, mode, search)
                    .map_or(Value::Error("#N/A"), |i| Value::Number(i as f64 + 1.0)),
            }
        }
        "XLOOKUP" => match xlookup(c)? {
            Arg::Scalar(v) => v,
            Arg::Range(values, _) if values.len() == 1 => values[0].clone(),
            Arg::Range(..) => {
                return Err(Unsupported("XLOOKUP returning several values".to_string()));
            }
        },
        "SINGLE" => {
            c.count(1..=1)?;
            c.scalar(0)?
        }
        _ => return Ok(None),
    }))
}
