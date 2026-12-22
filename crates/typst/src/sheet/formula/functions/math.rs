//! Trigonometry, logarithms, factorials and number tests.

use super::args::{Call, number, ok};
use super::*;

/// One-number functions: None is `#NUM!` (outside the domain).
fn unary(name: &str) -> Option<fn(f64) -> Option<f64>> {
    fn within(x: f64, lo: f64, hi: f64) -> Option<f64> {
        (lo..=hi).contains(&x).then_some(x)
    }
    Some(match name {
        "SIN" => |x| Some(x.sin()),
        "COS" => |x| Some(x.cos()),
        "TAN" => |x| Some(x.tan()),
        "ASIN" => |x| within(x, -1.0, 1.0).map(f64::asin),
        "ACOS" => |x| within(x, -1.0, 1.0).map(f64::acos),
        "ATAN" => |x| Some(x.atan()),
        "SINH" => |x| Some(x.sinh()),
        "COSH" => |x| Some(x.cosh()),
        "TANH" => |x| Some(x.tanh()),
        "ASINH" => |x| Some(x.asinh()),
        "ACOSH" => |x| (x >= 1.0).then(|| x.acosh()),
        "ATANH" => |x| (x.abs() < 1.0).then(|| x.atanh()),
        "RADIANS" => |x| Some(x.to_radians()),
        "DEGREES" => |x| Some(x.to_degrees()),
        "EXP" => |x| Some(x.exp()),
        "LN" => |x| (x > 0.0).then(|| x.ln()),
        "LOG10" => |x| (x > 0.0).then(|| x.log10()),
        "FACT" => |x| {
            let n = x.trunc();
            (0.0..=170.0)
                .contains(&n)
                .then(|| (1..=n as u32).map(f64::from).product())
        },
        "EVEN" => |x| Some(x.signum() * (x.abs() / 2.0).ceil() * 2.0),
        "ODD" => |x| {
            let up = ((x.abs() + 1.0) / 2.0).ceil() * 2.0 - 1.0;
            Some(if x < 0.0 { -up } else { up })
        },
        _ => return None,
    })
}

pub(super) fn call<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Value>> {
    if let Some(f) = unary(c.name) {
        c.count(1..=1)?;
        let x = ok!(c.num(0)?);
        return Ok(Some(f(x).map_or(Value::Error("#NUM!"), number)));
    }
    Ok(Some(match c.name {
        "LOG" => {
            c.count(1..=2)?;
            let x = ok!(c.num(0)?);
            let base = ok!(c.num_or(1, 10.0)?);
            if x <= 0.0 || base <= 0.0 {
                Value::Error("#NUM!")
            } else if base == 1.0 {
                Value::Error("#DIV/0!")
            } else {
                number(x.ln() / base.ln())
            }
        }
        "DELTA" => {
            c.count(1..=2)?;
            let (a, b) = (ok!(c.num(0)?), ok!(c.num_or(1, 0.0)?));
            Value::Number(if a == b { 1.0 } else { 0.0 })
        }
        "ATAN2" => {
            c.count(2..=2)?;
            let (x, y) = (ok!(c.num(0)?), ok!(c.num(1)?));
            if x == 0.0 && y == 0.0 {
                Value::Error("#DIV/0!")
            } else {
                number(y.atan2(x))
            }
        }
        "COMBIN" => {
            c.count(2..=2)?;
            let (n, k) = (ok!(c.num(0)?).trunc(), ok!(c.num(1)?).trunc());
            if n < 0.0 || k < 0.0 || k > n {
                Value::Error("#NUM!")
            } else {
                let k = k.min(n - k);
                number(
                    (0..k as u64)
                        .fold(1.0, |acc, i| acc * (n - i as f64) / (i as f64 + 1.0))
                        .round(),
                )
            }
        }
        "QUOTIENT" => {
            c.count(2..=2)?;
            let (a, b) = (ok!(c.num(0)?), ok!(c.num(1)?));
            if b == 0.0 {
                Value::Error("#DIV/0!")
            } else {
                number((a / b).trunc())
            }
        }
        "ISEVEN" | "ISODD" => {
            c.count(1..=1)?;
            let even = ok!(c.num(0)?).trunc() % 2.0 == 0.0;
            Value::Bool(even == (c.name == "ISEVEN"))
        }
        "HEX2DEC" => {
            c.count(1..=1)?;
            let text = ok!(c.text(0)?);
            let text = text.trim();
            match u64::from_str_radix(text, 16) {
                Ok(n) if !text.is_empty() && text.len() <= 10 => {
                    // Ten hex digits: two's complement over 40 bits.
                    let n = if n >= 1 << 39 {
                        n as f64 - (1u64 << 40) as f64
                    } else {
                        n as f64
                    };
                    Value::Number(n)
                }
                _ => Value::Error("#NUM!"),
            }
        }
        "NA" => {
            c.count(0..=0)?;
            Value::Error("#N/A")
        }
        "ERROR.TYPE" => {
            c.count(1..=1)?;
            match c.scalar(0)? {
                Value::Error(e) => {
                    let codes = [
                        "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
                    ];
                    codes
                        .iter()
                        .position(|code| *code == e)
                        .map_or(Value::Error("#N/A"), |i| Value::Number(i as f64 + 1.0))
                }
                _ => Value::Error("#N/A"),
            }
        }
        _ => return Ok(None),
    }))
}
