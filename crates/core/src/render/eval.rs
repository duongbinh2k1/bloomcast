//! Evaluating expressions against the data: path lookup, truthiness, comparisons.

use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Ordering;

use serde_json::{Number, Value};

use crate::format::{Decimal, is_truthy};
use crate::syntax::{Aggregate, ArithOp, CompareOp, Expr, Literal, Path, PathRoot, Segment};

/// One `#each` iteration.
pub(super) struct Frame<'d> {
    pub item: &'d Value,
    pub alias: Option<&'d str>,
    pub index_alias: Option<&'d str>,
    pub index: usize,
    pub length: usize,
}

/// The data and the loops currently open. `None` from a lookup means "missing".
pub(super) struct Scope<'d> {
    pub root: &'d Value,
    pub frames: Vec<Frame<'d>>,
    /// Data problems met while evaluating arithmetic (code, message), for
    /// the renderer to report.
    pub problems: RefCell<Vec<(&'static str, String)>>,
}

/// A number literal: whole values become JSON integers (`2`, not `2.0`), so
/// formatter arguments like `number:2` read as counts.
pub(super) fn number(n: f64) -> Value {
    const EXACT_INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0; // 2^53
    if n.fract() == 0.0 && n.abs() < EXACT_INTEGER_LIMIT {
        #[allow(clippy::cast_possible_truncation)] // whole and below 2^53: exact
        return Value::Number(Number::from(n as i64));
    }
    Number::from_f64(n).map_or(Value::Null, Value::Number)
}

/// A computed number as JSON: an integer when whole, a float when that
/// prints back the same digits, and otherwise the exact digits as text
/// (which formatters still read as a number).
fn decimal_value(number: &Decimal) -> Value {
    let text = number.text();
    if let Ok(int) = text.parse::<i64>() {
        return Value::Number(Number::from(int));
    }
    match text.parse::<f64>().ok().and_then(Number::from_f64) {
        Some(n) if n.to_string() == text => Value::Number(n),
        _ => Value::String(text),
    }
}

/// A value for a message, cut at 40 characters.
fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(40) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

fn int(n: usize) -> Value {
    Value::Number(Number::from(n))
}

fn walk<'d>(mut value: Cow<'d, Value>, segments: &[Segment]) -> Option<Cow<'d, Value>> {
    for segment in segments {
        value = match (value, segment) {
            (Cow::Borrowed(v), Segment::Field(name)) => Cow::Borrowed(v.as_object()?.get(name)?),
            (Cow::Borrowed(v), Segment::Index(i)) => Cow::Borrowed(v.as_array()?.get(*i)?),
            (Cow::Owned(v), Segment::Field(name)) => Cow::Owned(v.as_object()?.get(name)?.clone()),
            (Cow::Owned(v), Segment::Index(i)) => Cow::Owned(v.as_array()?.get(*i)?.clone()),
        };
    }
    Some(value)
}

impl<'d> Scope<'d> {
    fn current(&self) -> &'d Value {
        self.frames.last().map_or(self.root, |f| f.item)
    }

    pub fn lookup(&self, path: &Path) -> Option<Cow<'d, Value>> {
        match &path.root {
            PathRoot::Root => walk(Cow::Borrowed(self.root), &path.segments),
            PathRoot::Parent(levels) => {
                let depth = self.frames.len().checked_sub(*levels)?;
                let base = depth
                    .checked_sub(1)
                    .map_or(self.root, |i| self.frames[i].item);
                walk(Cow::Borrowed(base), &path.segments)
            }
            PathRoot::Special(name) => {
                let frame = self.frames.last()?;
                Some(Cow::Owned(match name.as_str() {
                    "index" => int(frame.index),
                    "number" => int(frame.index + 1),
                    "first" => Value::Bool(frame.index == 0),
                    "last" => Value::Bool(frame.index + 1 == frame.length),
                    "length" => int(frame.length),
                    _ => return None,
                }))
            }
            PathRoot::Current => {
                if let Some(Segment::Field(name)) = path.segments.first() {
                    for frame in self.frames.iter().rev() {
                        if frame.alias == Some(name.as_str()) {
                            return walk(Cow::Borrowed(frame.item), &path.segments[1..]);
                        }
                        if frame.index_alias == Some(name.as_str()) {
                            return walk(Cow::Owned(int(frame.index)), &path.segments[1..]);
                        }
                    }
                }
                walk(Cow::Borrowed(self.current()), &path.segments)
            }
        }
    }

    pub fn eval(&self, expr: &Expr) -> Option<Cow<'d, Value>> {
        let boolean = |b: bool| Some(Cow::Owned(Value::Bool(b)));
        match expr {
            Expr::Literal(literal) => Some(Cow::Owned(match literal {
                Literal::String(s) => Value::String(s.clone()),
                Literal::Number(n) => number(*n),
                Literal::Bool(b) => Value::Bool(*b),
                Literal::Null => Value::Null,
            })),
            Expr::Path(path) => self.lookup(path),
            Expr::Not(inner) => boolean(!self.truthy(inner)),
            Expr::Coalesce(left, right) => match self.eval(left) {
                Some(value) if !value.is_null() => Some(value),
                _ => self.eval(right),
            },
            Expr::Compare(left, op, right) => {
                let (l, r) = (self.eval(left), self.eval(right));
                let null = Value::Null;
                boolean(compare(
                    l.as_deref().unwrap_or(&null),
                    *op,
                    r.as_deref().unwrap_or(&null),
                ))
            }
            Expr::And(left, right) => boolean(self.truthy(left) && self.truthy(right)),
            Expr::Or(left, right) => boolean(self.truthy(left) || self.truthy(right)),
            Expr::Arith(left, op, right) => Some(Cow::Owned(self.arith(expr, left, *op, right))),
            Expr::Aggregate { func, list, field } => Some(Cow::Owned(self.aggregate(
                expr,
                *func,
                list,
                field.as_deref(),
            ))),
        }
    }

    fn problem(&self, code: &'static str, message: String) {
        self.problems.borrow_mut().push((code, message));
    }

    /// An operand as a number: `Ok(None)` for null, `Err` once reported.
    fn operand(&self, whole: &Expr, expr: &Expr) -> Result<Option<Decimal>, ()> {
        match self.eval(expr) {
            None => {
                if matches!(expr, Expr::Path(_)) {
                    self.problem("W101", format!("{expr} is missing from the data"));
                }
                Err(())
            }
            Some(value) if value.is_null() => Ok(None),
            Some(value) => Decimal::from_value(&value).map(Some).ok_or_else(|| {
                let message = format!(
                    "{{{{{whole}}}}}: {expr} is not a number ({})",
                    short(&value)
                );
                self.problem("W102", message);
            }),
        }
    }

    /// Exact decimal arithmetic. Null when an operand is null, missing or
    /// not a number, when dividing by zero, or when the result is too large.
    fn arith(&self, whole: &Expr, left: &Expr, op: ArithOp, right: &Expr) -> Value {
        let (Ok(l), Ok(r)) = (self.operand(whole, left), self.operand(whole, right)) else {
            return Value::Null;
        };
        let (Some(l), Some(r)) = (l, r) else {
            return Value::Null;
        };
        let result = match op {
            ArithOp::Add => l.add(&r),
            ArithOp::Sub => l.sub(&r),
            ArithOp::Mul => l.mul(&r),
            ArithOp::Div | ArithOp::Rem if r.is_zero() => {
                self.problem("W102", format!("{{{{{whole}}}}}: division by zero"));
                return Value::Null;
            }
            ArithOp::Div => l.div(&r),
            ArithOp::Rem => l.rem(&r),
        };
        match result {
            Some(result) => decimal_value(&result),
            None => {
                self.problem("W102", format!("{{{{{whole}}}}}: the result is too large"));
                Value::Null
            }
        }
    }

    /// `sum`, `count`, `min`, `max`, `avg` over a list (or a field of each
    /// item, a dotted path). Null and missing values are skipped.
    fn aggregate(&self, whole: &Expr, func: Aggregate, list: &Expr, field: Option<&str>) -> Value {
        let items: Vec<Value> = match self.eval(list) {
            None => {
                if matches!(list, Expr::Path(_)) {
                    self.problem("W101", format!("{list} is missing from the data"));
                }
                return Value::Null;
            }
            Some(value) => match value.into_owned() {
                Value::Array(items) => items,
                Value::Null => Vec::new(),
                other => {
                    let message =
                        format!("{{{{{whole}}}}}: {list} is not a list ({})", short(&other));
                    self.problem("W102", message);
                    return Value::Null;
                }
            },
        };
        let values = items.iter().filter_map(|item| match field {
            None => Some(item),
            Some(field) => field
                .split('.')
                .try_fold(item, |v, name| v.as_object()?.get(name)),
        });
        let present: Vec<&Value> = values.filter(|v| !v.is_null()).collect();
        if func == Aggregate::Count {
            return Value::Number(Number::from(present.len()));
        }
        let mut numbers = Vec::with_capacity(present.len());
        for value in present {
            match Decimal::from_value(value) {
                Some(number) => numbers.push(number),
                None => {
                    let message = format!("{{{{{whole}}}}}: {} is not a number", short(value));
                    self.problem("W102", message);
                    return Value::Null;
                }
            }
        }
        let zero = Decimal::parse("0").unwrap_or_else(|| unreachable!("0 is a number"));
        let sum = || numbers.iter().try_fold(zero.clone(), |acc, n| acc.add(n));
        let pick = |wanted: Ordering| {
            numbers
                .iter()
                .try_fold(None::<Decimal>, |best, n| match best {
                    Some(b) if b.cmp_value(n)? != wanted.reverse() => Some(Some(b)),
                    _ => Some(Some(n.clone())),
                })
        };
        let result = match func {
            Aggregate::Sum => sum(),
            Aggregate::Avg if numbers.is_empty() => return Value::Null,
            Aggregate::Avg => {
                let count = Decimal::parse(&numbers.len().to_string());
                sum().zip(count).and_then(|(s, c)| s.div(&c))
            }
            Aggregate::Min => match pick(Ordering::Less) {
                Some(Some(min)) => Some(min),
                Some(None) => return Value::Null,
                None => None,
            },
            Aggregate::Max => match pick(Ordering::Greater) {
                Some(Some(max)) => Some(max),
                Some(None) => return Value::Null,
                None => None,
            },
            Aggregate::Count => unreachable!("counted above"),
        };
        match result {
            Some(result) => decimal_value(&result),
            None => {
                self.problem("W102", format!("{{{{{whole}}}}}: the result is too large"));
                Value::Null
            }
        }
    }

    pub fn truthy(&self, expr: &Expr) -> bool {
        self.eval(expr).is_some_and(|v| is_truthy(&v))
    }
}

/// Numbers compare by value (`3 == 3.0`); other types only with their own type.
/// Ordering between different types is always false.
fn compare(left: &Value, op: CompareOp, right: &Value) -> bool {
    let ordering = match (left, right) {
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .zip(b.as_f64())
            .and_then(|(a, b)| a.partial_cmp(&b)),
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        (a, b) => match op {
            CompareOp::Eq => return a == b,
            CompareOp::Ne => return a != b,
            _ => None,
        },
    };
    let Some(ordering) = ordering else {
        return op == CompareOp::Ne;
    };
    match op {
        CompareOp::Eq => ordering == Ordering::Equal,
        CompareOp::Ne => ordering != Ordering::Equal,
        CompareOp::Gt => ordering == Ordering::Greater,
        CompareOp::Ge => ordering != Ordering::Less,
        CompareOp::Lt => ordering == Ordering::Less,
        CompareOp::Le => ordering != Ordering::Greater,
    }
}
