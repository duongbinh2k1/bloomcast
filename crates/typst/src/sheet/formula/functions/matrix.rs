//! Matrices and sums over paired arrays: `TRANSPOSE`, `MMULT`, `MINVERSE`
//! (which return arrays), `MDETERM`, `SUMSQ` and `SUMX2MY2`, `SUMX2PY2`,
//! `SUMXMY2`. Their array arguments are evaluated in array mode.

use super::args::{Call, cells, number};
use super::*;

/// Largest matrix `MINVERSE` and `MDETERM` take (Excel allows 73 rows of
/// 73; elimination is cubic).
const MAX_SQUARE: usize = 200;

/// A matrix argument: its numbers row by row, rows and columns; `Err`
/// with the error to return when a cell is not a number.
fn matrix(arg: Arg) -> Result<(Vec<f64>, usize, usize), Value> {
    let (values, cols) = cells(arg);
    let rows = values.len().checked_div(cols).unwrap_or(0);
    let numbers = values
        .iter()
        .map(|v| match v {
            Value::Number(n) => Ok(*n),
            Value::Error(e) => Err(Value::Error(e)),
            _ => Err(Value::Error("#VALUE!")),
        })
        .collect::<Result<Vec<f64>, Value>>()?;
    Ok((numbers, rows, cols))
}

/// Gaussian elimination with partial pivoting: the determinant and, when
/// asked, the inverse (None when singular).
fn eliminate(mut a: Vec<f64>, n: usize, invert: bool) -> (f64, Option<Vec<f64>>) {
    let mut inv: Vec<f64> = (0..n * n)
        .map(|i| if i / n == i % n { 1.0 } else { 0.0 })
        .collect();
    let mut det = 1.0;
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&x, &y| a[x * n + col].abs().total_cmp(&a[y * n + col].abs()))
            .unwrap_or(col);
        if a[pivot * n + col] == 0.0 {
            return (0.0, None);
        }
        if pivot != col {
            for k in 0..n {
                a.swap(pivot * n + k, col * n + k);
                inv.swap(pivot * n + k, col * n + k);
            }
            det = -det;
        }
        let p = a[col * n + col];
        det *= p;
        for k in 0..n {
            a[col * n + k] /= p;
            inv[col * n + k] /= p;
        }
        for row in (0..n).filter(|&r| r != col) {
            let f = a[row * n + col];
            if f != 0.0 {
                for k in 0..n {
                    a[row * n + k] -= f * a[col * n + k];
                    inv[row * n + k] -= f * inv[col * n + k];
                }
            }
        }
    }
    (det, invert.then_some(inv))
}

/// The square matrix of argument 0, or the error to return.
fn square<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Result<(Vec<f64>, usize), Value>> {
    c.count(1..=1)?;
    let (m, rows, cols) = match matrix(c.array(0)?) {
        Ok(m) => m,
        Err(e) => return Ok(Err(e)),
    };
    if rows != cols || rows == 0 {
        return Ok(Err(Value::Error("#VALUE!")));
    }
    if rows > MAX_SQUARE {
        return Err(Unsupported(format!("{} of {rows} rows", c.name)));
    }
    Ok(Ok((m, rows)))
}

/// The functions here returning arrays.
pub(super) fn call_array<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Arg>> {
    Ok(Some(match c.name {
        "TRANSPOSE" => {
            c.count(1..=1)?;
            let (values, cols) = cells(c.array(0)?);
            let rows = values.len().checked_div(cols).unwrap_or(0);
            let out = (0..cols)
                .flat_map(|j| (0..rows).map(move |i| (i, j)))
                .map(|(i, j)| values[i * cols + j].clone())
                .collect();
            Arg::Range(out, rows)
        }
        "MMULT" => {
            c.count(2..=2)?;
            let (a, b) = (c.array(0)?, c.array(1)?);
            let ((a, ar, ac), (b, br, bc)) = match (matrix(a), matrix(b)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => return Ok(Some(Arg::Scalar(e))),
            };
            if ac != br || ar.saturating_mul(bc) > 1_000_000 {
                return Ok(Some(Arg::Scalar(Value::Error("#VALUE!"))));
            }
            let out = (0..ar * bc)
                .map(|k| {
                    let (i, j) = (k / bc, k % bc);
                    number((0..ac).map(|t| a[i * ac + t] * b[t * bc + j]).sum())
                })
                .collect();
            Arg::Range(out, bc)
        }
        "MINVERSE" => match square(c)? {
            Err(e) => Arg::Scalar(e),
            Ok((m, n)) => match eliminate(m, n, true).1 {
                None => Arg::Scalar(Value::Error("#NUM!")),
                Some(inv) => Arg::Range(inv.into_iter().map(number).collect(), n),
            },
        },
        _ => return Ok(None),
    }))
}

/// The functions here returning one value.
pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    Ok(Some(match c.name {
        "MDETERM" => match square(c)? {
            Err(e) => e,
            Ok((m, n)) => number(eliminate(m, n, false).0),
        },
        "SUMSQ" => {
            let mut total = 0.0;
            for i in 0..c.len() {
                for v in cells(c.array(i)?).0 {
                    match v {
                        Value::Number(n) => total += n * n,
                        Value::Error(e) => return Ok(Some(Value::Error(e))),
                        _ => {}
                    }
                }
            }
            number(total)
        }
        "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" => {
            c.count(2..=2)?;
            let (xs, ys) = (cells(c.array(0)?).0, cells(c.array(1)?).0);
            if xs.len() != ys.len() {
                return Ok(Some(Value::Error("#N/A")));
            }
            let mut total = 0.0;
            for (x, y) in xs.iter().zip(&ys) {
                let (x, y) = match (x, y) {
                    (Value::Error(e), _) | (_, Value::Error(e)) => {
                        return Ok(Some(Value::Error(e)));
                    }
                    (Value::Number(x), Value::Number(y)) => (x, y),
                    // Pairs with text, blanks or logicals are left out.
                    _ => continue,
                };
                total += match c.name {
                    "SUMX2MY2" => x * x - y * y,
                    "SUMX2PY2" => x * x + y * y,
                    _ => (x - y) * (x - y),
                };
            }
            number(total)
        }
        _ => return Ok(None),
    }))
}
