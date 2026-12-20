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

/// Where `XLOOKUP`/`XMATCH` find `wanted` among `keys`: `mode` 0 exact,
/// -1 exact or next smaller, 1 exact or next larger, 2 wildcards;
/// `reverse` searches from the end.
fn find(wanted: &Value, keys: &[Value], mode: i64, reverse: bool) -> Option<usize> {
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
        "XLOOKUP" | "XMATCH" => {
            let xlookup = c.name == "XLOOKUP";
            c.count(if xlookup { 3..=6 } else { 2..=4 })?;
            let wanted = c.scalar(0)?;
            let (keys, _) = cells(c.arg(1)?);
            let (mode_at, search_at) = if xlookup { (4, 5) } else { (2, 3) };
            let mode = ok!(c.num_or(mode_at, 0.0)?) as i64;
            let search = ok!(c.num_or(search_at, 1.0)?) as i64;
            if !(-1..=2).contains(&mode) || ![1, -1, 2, -2].contains(&search) {
                return Ok(Some(Value::Error("#VALUE!")));
            }
            let found = find(&wanted, &keys, mode, search < 0);
            if !xlookup {
                return Ok(Some(
                    found.map_or(Value::Error("#N/A"), |i| Value::Number(i as f64 + 1.0)),
                ));
            }
            let (results, _) = cells(c.arg(2)?);
            match found {
                None if !c.missing(3) => c.scalar(3)?,
                None => Value::Error("#N/A"),
                // One column or row of results, as long as the keys.
                Some(i) if results.len() == keys.len() => results[i].clone(),
                Some(_) => {
                    return Err(Unsupported("XLOOKUP returning several values".to_string()));
                }
            }
        }
        "SINGLE" => {
            c.count(1..=1)?;
            c.scalar(0)?
        }
        _ => return Ok(None),
    }))
}
