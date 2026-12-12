//! Evaluating expressions against the data: path lookup, truthiness, comparisons.

use std::borrow::Cow;
use std::cmp::Ordering;

use serde_json::{Number, Value};

use crate::format::is_truthy;
use crate::syntax::{CompareOp, Expr, Literal, Path, PathRoot, Segment};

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
