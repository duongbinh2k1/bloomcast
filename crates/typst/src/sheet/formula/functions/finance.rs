//! Loan and investment functions: payments, present and future values,
//! periods, net present value and rates of return.

use super::args::{Call, number, ok};
use super::stats::numbers;
use super::*;

/// Newton steps `IRR` and `RATE` take at most, as Excel.
const MAX_STEPS: usize = 50;
const TOLERANCE: f64 = 1e-10;

/// `(1+r)^n`, and the annuity factor `((1+r)^n - 1) / r` (n when r is 0).
fn growth(rate: f64, periods: f64) -> (f64, f64) {
    if rate == 0.0 {
        (1.0, periods)
    } else {
        let g = (1.0 + rate).powf(periods);
        (g, (g - 1.0) / rate)
    }
}

/// The sum `pv·g + pmt·(1+r·type)·annuity + fv` that is zero for a
/// balanced loan.
fn balance(rate: f64, periods: f64, pmt: f64, pv: f64, fv: f64, due: f64) -> f64 {
    let (g, annuity) = growth(rate, periods);
    pv * g + pmt * (1.0 + rate * due) * annuity + fv
}

/// A root of `f` near `guess` by Newton's method (numeric derivative).
fn solve(guess: f64, f: impl Fn(f64) -> f64) -> Option<f64> {
    let mut x = guess;
    for _ in 0..MAX_STEPS {
        let y = f(x);
        if y.abs() < TOLERANCE {
            return Some(x);
        }
        let h = 1e-7 * x.abs().max(1e-3);
        let slope = (f(x + h) - y) / h;
        if slope == 0.0 || !slope.is_finite() {
            return None;
        }
        let next = x - y / slope;
        if !next.is_finite() || next <= -1.0 {
            return None;
        }
        if (next - x).abs() < TOLERANCE * x.abs().max(1.0) {
            return Some(next);
        }
        x = next;
    }
    None
}

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    Ok(Some(match c.name {
        "PMT" => {
            c.count(3..=5)?;
            let (rate, n, pv) = (ok!(c.num(0)?), ok!(c.num(1)?), ok!(c.num(2)?));
            let fv = ok!(c.num_or(3, 0.0)?);
            let due = f64::from(ok!(c.num_or(4, 0.0)?) != 0.0);
            let (g, annuity) = growth(rate, n);
            if annuity == 0.0 {
                return Ok(Some(Value::Error("#NUM!")));
            }
            number(-(pv * g + fv) / ((1.0 + rate * due) * annuity))
        }
        "PV" => {
            c.count(3..=5)?;
            let (rate, n, pmt) = (ok!(c.num(0)?), ok!(c.num(1)?), ok!(c.num(2)?));
            let fv = ok!(c.num_or(3, 0.0)?);
            let due = f64::from(ok!(c.num_or(4, 0.0)?) != 0.0);
            let (g, annuity) = growth(rate, n);
            number(-(fv + pmt * (1.0 + rate * due) * annuity) / g)
        }
        "FV" => {
            c.count(3..=5)?;
            let (rate, n, pmt) = (ok!(c.num(0)?), ok!(c.num(1)?), ok!(c.num(2)?));
            let pv = ok!(c.num_or(3, 0.0)?);
            let due = f64::from(ok!(c.num_or(4, 0.0)?) != 0.0);
            number(-balance(rate, n, pmt, pv, 0.0, due))
        }
        "NPER" => {
            c.count(3..=5)?;
            let (rate, pmt, pv) = (ok!(c.num(0)?), ok!(c.num(1)?), ok!(c.num(2)?));
            let fv = ok!(c.num_or(3, 0.0)?);
            let due = f64::from(ok!(c.num_or(4, 0.0)?) != 0.0);
            if rate == 0.0 {
                if pmt == 0.0 {
                    return Ok(Some(Value::Error("#NUM!")));
                }
                number(-(pv + fv) / pmt)
            } else {
                let z = pmt * (1.0 + rate * due) / rate;
                let ratio = (z - fv) / (pv + z);
                if ratio <= 0.0 {
                    return Ok(Some(Value::Error("#NUM!")));
                }
                number(ratio.ln() / (1.0 + rate).ln())
            }
        }
        "NPV" => {
            c.count(2..=255)?;
            let rate = ok!(c.num(0)?);
            let flows = c.rest(1)?;
            let flows = ok!(numbers(&flows));
            number(
                flows
                    .iter()
                    .enumerate()
                    .map(|(i, v)| v / (1.0 + rate).powi(i as i32 + 1))
                    .sum(),
            )
        }
        "IRR" => {
            c.count(1..=2)?;
            let flows = c.arg(0)?;
            let flows = ok!(numbers(std::slice::from_ref(&flows)));
            let guess = ok!(c.num_or(1, 0.1)?);
            let npv = |r: f64| {
                flows
                    .iter()
                    .enumerate()
                    .map(|(i, v)| v / (1.0 + r).powi(i as i32))
                    .sum::<f64>()
            };
            let mixed = flows.iter().any(|v| *v > 0.0) && flows.iter().any(|v| *v < 0.0);
            match solve(guess, npv).filter(|_| mixed) {
                Some(r) => number(r),
                None => Value::Error("#NUM!"),
            }
        }
        "RATE" => {
            c.count(3..=6)?;
            let (n, pmt, pv) = (ok!(c.num(0)?), ok!(c.num(1)?), ok!(c.num(2)?));
            let fv = ok!(c.num_or(3, 0.0)?);
            let due = f64::from(ok!(c.num_or(4, 0.0)?) != 0.0);
            let guess = ok!(c.num_or(5, 0.1)?);
            match solve(guess, |r| balance(r, n, pmt, pv, fv, due)) {
                Some(r) => number(r),
                None => Value::Error("#NUM!"),
            }
        }
        _ => return Ok(None),
    }))
}
