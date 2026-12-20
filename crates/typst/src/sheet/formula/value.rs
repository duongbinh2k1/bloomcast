//! Arithmetic, comparison and coercion of cell values, and criteria.

use super::*;

pub(super) fn sum(numbers: &[f64]) -> f64 {
    numbers.iter().fold(0.0, |acc, n| tidy(acc + n, acc, *n))
}

/// Excel drops the last bits of a sum or difference that cancels out
/// (0.1 + 0.2 - 0.3 = 0).
pub(super) fn tidy(result: f64, a: f64, b: f64) -> f64 {
    let scale = a.abs().max(b.abs());
    if scale > 0.0 && result.abs() < scale * 1e-15 {
        0.0
    } else {
        result
    }
}

pub(super) fn round(x: f64, digits: i32, mode: &str) -> f64 {
    let factor = 10f64.powi(digits);
    // Decide on 15 significant digits, as Excel does.
    let scaled: f64 = format!("{:.14e}", x * factor).parse().unwrap_or(x * factor);
    let r = match mode {
        "ROUNDUP" => scaled.abs().ceil() * scaled.signum(),
        "ROUNDDOWN" => scaled.trunc(),
        _ => scaled.abs().round() * scaled.signum(),
    };
    r / factor
}

pub(super) fn number_op(v: &Value, f: impl Fn(f64) -> Value) -> Value {
    match to_number(v) {
        Ok(n) => f(n),
        Err(e) => e,
    }
}

pub(super) fn binary(op: Op, a: &Value, b: &Value) -> Value {
    if let Value::Error(e) = a {
        return Value::Error(e);
    }
    if let Value::Error(e) = b {
        return Value::Error(e);
    }
    match op {
        Op::Concat => match (to_text(a), to_text(b)) {
            (Ok(x), Ok(y)) => Value::Text(x + &y),
            (Err(e), _) | (_, Err(e)) => e,
        },
        Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            use std::cmp::Ordering::*;
            let order = compare(a, b);
            Value::Bool(match op {
                Op::Eq => order == Equal,
                Op::Ne => order != Equal,
                Op::Lt => order == Less,
                Op::Le => order != Greater,
                Op::Gt => order == Greater,
                _ => order != Less,
            })
        }
        _ => {
            let (x, y) = match (to_number(a), to_number(b)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(e), _) | (_, Err(e)) => return e,
            };
            let r = match op {
                Op::Add => tidy(x + y, x, y),
                Op::Sub => tidy(x - y, x, y),
                Op::Mul => x * y,
                Op::Div if y == 0.0 => return Value::Error("#DIV/0!"),
                Op::Div => x / y,
                _ => x.powf(y),
            };
            if r.is_finite() {
                Value::Number(r)
            } else {
                Value::Error("#NUM!")
            }
        }
    }
}

/// Whether `a op b` holds for a comparison operator.
pub fn compare_values(a: &Value, b: &Value, op: Op) -> bool {
    binary(op, a, b) == Value::Bool(true)
}

/// Excel's order: numbers < text < booleans; text ignores case; an empty
/// cell is 0, "" or FALSE as the other side needs.
pub(super) fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Number(_) => 0,
            Value::Text(_) => 1,
            Value::Bool(_) => 2,
            _ => 3,
        }
    }
    let fill = |v: &Value, other: &Value| match (v, other) {
        (Value::Empty, Value::Text(_)) => Value::Text(String::new()),
        (Value::Empty, Value::Bool(_)) => Value::Bool(false),
        (Value::Empty, _) => Value::Number(0.0),
        (v, _) => v.clone(),
    };
    let (a, b) = (fill(a, b), fill(b, a));
    match (&a, &b) {
        (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(&a).cmp(&rank(&b)),
    }
}

/// A number from a value, or the error to return.
pub fn to_number(v: &Value) -> Result<f64, Value> {
    match v {
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Empty => Ok(0.0),
        Value::Text(s) => {
            let t = s.trim();
            let (t, percent) = match t.strip_suffix('%') {
                Some(t) => (t, true),
                None => (t, false),
            };
            t.replace(',', "")
                .parse::<f64>()
                .ok()
                // Rust also reads "nan" and "inf", which Excel does not.
                .filter(|n| n.is_finite())
                .ok_or(())
                .map(|n| if percent { n / 100.0 } else { n })
                .map_err(|_| Value::Error("#VALUE!"))
        }
        Value::Error(e) => Err(Value::Error(e)),
    }
}

pub(super) fn to_text(v: &Value) -> Result<String, Value> {
    match v {
        Value::Number(n) => Ok(numfmt::general(*n)),
        Value::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_string()),
        Value::Empty => Ok(String::new()),
        Value::Text(s) => Ok(s.clone()),
        Value::Error(e) => Err(Value::Error(e)),
    }
}

pub(super) fn to_bool(v: &Value) -> Result<bool, Value> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(*n != 0.0),
        Value::Empty => Ok(false),
        Value::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
        Value::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
        Value::Text(_) => Err(Value::Error("#VALUE!")),
        Value::Error(e) => Err(Value::Error(e)),
    }
}

/// A criterion of SUMIF/COUNTIF: `">=5"`, `"abc*"`, 5…
pub(super) enum Criterion {
    Equal(Value),
    Compare(Op, Value),
    Pattern(String, bool),
}

impl Criterion {
    pub(super) fn new(v: &Value) -> Self {
        let Value::Text(s) = v else {
            return Self::Equal(v.clone());
        };
        for (prefix, op) in [
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<>", Op::Ne),
            ("<", Op::Lt),
            (">", Op::Gt),
            ("=", Op::Eq),
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let value = rest
                    .trim()
                    .parse::<f64>()
                    .map_or_else(|_| Value::Text(rest.to_string()), Value::Number);
                if matches!(value, Value::Text(_)) && matches!(op, Op::Eq | Op::Ne) {
                    return Self::Pattern(rest.to_lowercase(), op == Op::Ne);
                }
                return Self::Compare(op, value);
            }
        }
        if let Ok(n) = s.trim().parse::<f64>() {
            return Self::Equal(Value::Number(n));
        }
        Self::Pattern(s.to_lowercase(), false)
    }

    pub(super) fn matches(&self, v: &Value) -> bool {
        match self {
            Self::Equal(w) => match (v, w) {
                (Value::Number(a), Value::Number(b)) => a == b,
                (Value::Text(a), Value::Text(b)) => a.eq_ignore_ascii_case(b),
                (Value::Bool(a), Value::Bool(b)) => a == b,
                (Value::Text(a), Value::Number(b)) => a.trim().parse::<f64>() == Ok(*b),
                _ => false,
            },
            Self::Compare(op, w) => {
                // Numbers compare with numbers, text with text.
                if std::mem::discriminant(v) != std::mem::discriminant(w) {
                    return *op == Op::Ne;
                }
                binary(*op, v, w) == Value::Bool(true)
            }
            Self::Pattern(p, negate) => {
                let text = match v {
                    Value::Text(s) => s.to_lowercase(),
                    Value::Empty => String::new(),
                    _ => return *negate,
                };
                wildcard(p, &text) != *negate
            }
        }
    }
}

/// `*` and `?` wildcards, `~` escapes. Linear-space dynamic programming over
/// pattern positions, so a pattern with many `*` cannot backtrack
/// exponentially on untrusted cell text.
pub(super) fn wildcard(pattern: &str, text: &str) -> bool {
    enum Atom {
        Any,
        One,
        Char(char),
    }
    let mut atoms = Vec::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        atoms.push(match c {
            '*' => Atom::Any,
            '?' => Atom::One,
            '~' if chars.peek().is_some() => Atom::Char(chars.next().unwrap_or('~')),
            c => Atom::Char(c),
        });
    }
    // `matched[j]`: the text read so far matches the first `j` atoms.
    let mut matched = vec![false; atoms.len() + 1];
    matched[0] = true;
    for j in 0..atoms.len() {
        matched[j + 1] = matched[j] && matches!(atoms[j], Atom::Any);
    }
    for c in text.chars() {
        let mut next = vec![false; atoms.len() + 1];
        for (j, atom) in atoms.iter().enumerate() {
            next[j + 1] = match atom {
                Atom::Any => next[j] || matched[j + 1],
                Atom::One => matched[j],
                Atom::Char(a) => matched[j] && *a == c,
            };
        }
        matched = next;
    }
    matched[atoms.len()]
}
