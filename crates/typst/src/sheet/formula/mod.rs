//! A small spreadsheet formula evaluator. Bloomcast drops the cached
//! results of formulas when it renders a workbook (Excel recalculates on
//! open), so the PDF needs them computed: arithmetic, comparisons, text
//! joins, references and ranges across sheets (3-D ranges too), defined
//! names, table references, array constants, and the functions report
//! templates use. Anything else is `Unsupported`, so the document goes to
//! LibreOffice instead of printing a wrong number.

use std::collections::HashMap;

use super::numfmt;

mod functions;
mod parse;
mod reference;
mod value;

pub use reference::{Table, TableRef, TableRows};
use reference::{Target, is_3d, is_reference};

pub use parse::{cell_ref, parse};
use value::*;
pub use value::{compare_values, to_number};

/// A computed cell value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(&'static str),
}

/// A formula or function this evaluator does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub String);

/// A cell reference, already moved to the cell it is evaluated in.
#[derive(Debug, Clone, PartialEq)]
pub struct Ref {
    pub sheet: Option<String>,
    pub row: u32,
    pub col: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(&'static str),
    Ref(Ref),
    /// Inclusive corners; whole rows or columns use `u32::MAX`.
    Range(Ref, Ref),
    Name(String),
    Neg(Box<Expr>),
    Percent(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// An array constant (`{1,2;3,4}`): values row by row, and columns.
    Array(Vec<Value>, usize),
    /// A table reference (`Sales[Amount]`, `[@Qty]`).
    Table(TableRef),
    /// A union of references or values (`(A1,C1:C4)`).
    Union(Vec<Expr>),
    /// An argument left out (`IF(a,,b)`).
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// What the evaluator reads cells and names from.
pub trait Book {
    fn sheet(&self, name: &str) -> Option<usize>;
    /// The stored (non-formula) value of a cell.
    fn value(&self, sheet: usize, row: u32, col: u32) -> Value;
    fn formula(&self, sheet: usize, row: u32, col: u32) -> Option<&Expr>;
    /// A defined name's formula text, for `sheet` (local names first).
    fn name(&self, name: &str, sheet: usize) -> Option<&str>;
    /// Last used row and column of a sheet (bounds whole rows and columns).
    fn extent(&self, sheet: usize) -> (u32, u32);
    fn date1904(&self) -> bool;
    /// A table by name (case ignored).
    fn table(&self, name: &str) -> Option<&Table>;
    /// The table a cell is in.
    fn table_at(&self, sheet: usize, row: u32, col: u32) -> Option<&Table>;
    /// The date and time `TODAY` and `NOW` give, as a serial number.
    fn now(&self) -> f64;
    /// Every formula's value is stored as the cell's value already.
    fn computed(&self) -> bool {
        false
    }
    /// Whether a row is hidden, and by a filter (for `SUBTOTAL`).
    fn row_state(&self, _sheet: usize, _row: u32) -> RowState {
        RowState::Shown
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Shown,
    /// Hidden by hand.
    Hidden,
    /// Hidden by a filter.
    Filtered,
}

/// Formulas waiting on one another at most (a template's formulas are
/// untrusted; each level takes stack, grown on the heap when short).
const MAX_DEPTH: usize = 2_000;
/// Names and `INDIRECT`s resolving one inside the other at most.
const MAX_NAME_DEPTH: usize = 64;
/// Stack kept free before going deeper, and the size of a new segment.
const RED_ZONE: usize = 256 * 1024;
const STACK_SEGMENT: usize = 4 * 1024 * 1024;

/// Runs `f` with enough stack, adding a segment when this one runs short.
pub(super) fn deeper<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(RED_ZONE, STACK_SEGMENT, f)
}

/// Evaluates formulas, each cell once.
pub struct Evaluator<'a, B: Book> {
    book: &'a B,
    done: HashMap<(usize, u32, u32), Value>,
    running: Vec<(usize, u32, u32)>,
    /// Names and `INDIRECT`s being resolved, one inside the other.
    names: usize,
}

enum Arg {
    Scalar(Value),
    /// Values row by row, and the number of columns.
    Range(Vec<Value>, usize),
}

type Res<T> = Result<T, Unsupported>;

impl<'a, B: Book> Evaluator<'a, B> {
    pub fn new(book: &'a B) -> Self {
        Self {
            book,
            done: HashMap::new(),
            running: Vec::new(),
            names: 0,
        }
    }

    /// The value shown in a cell: its formula's result, or what it holds.
    pub fn cell(&mut self, sheet: usize, row: u32, col: u32) -> Res<Value> {
        let key = (sheet, row, col);
        if let Some(v) = self.done.get(&key) {
            return Ok(v.clone());
        }
        let formula = match self.book.formula(sheet, row, col) {
            Some(formula) if !self.book.computed() => formula,
            _ => return Ok(self.book.value(sheet, row, col)),
        };
        if self.running.contains(&key) {
            return Err(Unsupported("circular reference".to_string()));
        }
        if self.running.len() >= MAX_DEPTH {
            return Err(Unsupported(
                "formulas depending on each other too deeply".to_string(),
            ));
        }
        self.running.push(key);
        let result = self.scalar(formula, sheet, (row, col));
        self.running.pop();
        let value = result?;
        let value = match value {
            Value::Empty => Value::Number(0.0),
            v => v,
        };
        self.done.insert(key, value.clone());
        Ok(value)
    }

    /// Evaluates an expression in the cell at `at` of `sheet` (for
    /// conditional formats).
    pub fn eval(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Value> {
        self.scalar(expr, sheet, at)
    }

    fn sheet_of(&self, r: &Ref, current: usize) -> Res<usize> {
        match &r.sheet {
            None => Ok(current),
            Some(name) => self.sheet_named(name),
        }
    }

    fn sheet_named(&self, name: &str) -> Res<usize> {
        self.book
            .sheet(name)
            .ok_or_else(|| Unsupported(format!("reference to sheet {name}")))
    }

    /// The one value an expression gives where a formula expects one.
    fn scalar(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Value> {
        deeper(|| self.scalar_here(expr, sheet, at))
    }

    fn scalar_here(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Value> {
        match expr {
            Expr::Ref(r) if !is_3d(r) => {
                let s = self.sheet_of(r, sheet)?;
                self.cell(s, r.row, r.col)
            }
            e if is_reference(e) => match self.target(e, sheet, at)? {
                Target::Area(area) => self.intersect(&area, at),
                Target::Value(arg) => single(arg),
            },
            Expr::Neg(inner) => {
                let v = self.scalar(inner, sheet, at)?;
                Ok(number_op(&v, |n| Value::Number(-n)))
            }
            Expr::Percent(inner) => {
                let v = self.scalar(inner, sheet, at)?;
                Ok(number_op(&v, |n| Value::Number(n / 100.0)))
            }
            Expr::Binary(op, a, b) => {
                let a = self.scalar(a, sheet, at)?;
                let b = self.scalar(b, sheet, at)?;
                Ok(binary(*op, &a, &b))
            }
            _ => {
                let arg = self.arg(expr, sheet, at)?;
                single(arg)
            }
        }
    }

    /// A value or an array of values: references give their cells, and
    /// operators work cell by cell (as in `SUMPRODUCT((A1:A9="x")*B1:B9)`).
    fn arg(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Arg> {
        deeper(|| self.arg_here(expr, sheet, at))
    }

    fn arg_here(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Arg> {
        Ok(match expr {
            Expr::Number(n) => Arg::Scalar(Value::Number(*n)),
            Expr::Text(s) => Arg::Scalar(Value::Text(s.clone())),
            Expr::Bool(b) => Arg::Scalar(Value::Bool(*b)),
            Expr::Error(e) => Arg::Scalar(Value::Error(e)),
            Expr::Missing => Arg::Scalar(Value::Empty),
            Expr::Array(values, cols) => Arg::Range(values.clone(), *cols),
            Expr::Ref(r) if !is_3d(r) => {
                let s = self.sheet_of(r, sheet)?;
                Arg::Scalar(self.cell(s, r.row, r.col)?)
            }
            e if is_reference(e) => match self.target(e, sheet, at)? {
                Target::Area(area) => self.area(&area)?,
                Target::Value(arg) => arg,
            },
            Expr::Union(parts) => {
                let mut values = Vec::new();
                for part in parts {
                    match self.arg(part, sheet, at)? {
                        Arg::Scalar(v) => values.push(v),
                        Arg::Range(v, _) => values.extend(v),
                    }
                }
                Arg::Range(values, 1)
            }
            Expr::Neg(inner) => {
                let v = self.arg(inner, sheet, at)?;
                map(v, |v| number_op(v, |n| Value::Number(-n)))
            }
            Expr::Percent(inner) => {
                let v = self.arg(inner, sheet, at)?;
                map(v, |v| number_op(v, |n| Value::Number(n / 100.0)))
            }
            Expr::Binary(op, a, b) => {
                let a = self.arg(a, sheet, at)?;
                let b = self.arg(b, sheet, at)?;
                zip(a, b, |x, y| binary(*op, x, y))?
            }
            Expr::Call(name, args) => Arg::Scalar(self.call(name, args, sheet, at)?),
            // References are matched above.
            Expr::Ref(_) | Expr::Range(..) | Expr::Name(_) | Expr::Table(_) => {
                unreachable!("references are resolved above")
            }
        })
    }

    fn values(&mut self, args: &[Expr], sheet: usize, at: (u32, u32)) -> Res<Vec<Arg>> {
        args.iter().map(|a| self.arg(a, sheet, at)).collect()
    }
}

/// The one value of an argument: arrays of more than one value would
/// spill or show `#VALUE!` depending on the Excel version.
fn single(arg: Arg) -> Res<Value> {
    match arg {
        Arg::Scalar(v) => Ok(v),
        Arg::Range(values, _) if values.len() == 1 => {
            Ok(values.into_iter().next().unwrap_or(Value::Empty))
        }
        Arg::Range(..) => Err(Unsupported(
            "an array where a single value is expected".to_string(),
        )),
    }
}

/// Rows and columns of an argument.
fn shape(arg: &Arg) -> (usize, usize) {
    match arg {
        Arg::Scalar(_) => (1, 1),
        Arg::Range(values, cols) => (values.len().checked_div(*cols).unwrap_or(0), *cols),
    }
}

fn map(arg: Arg, f: impl Fn(&Value) -> Value) -> Arg {
    match arg {
        Arg::Scalar(v) => Arg::Scalar(f(&v)),
        Arg::Range(values, cols) => Arg::Range(values.iter().map(f).collect(), cols),
    }
}

/// Applies `f` cell by cell; a single row, column or value is repeated
/// along the other array, and cells past a shorter one are `#N/A`.
fn zip(a: Arg, b: Arg, f: impl Fn(&Value, &Value) -> Value) -> Res<Arg> {
    if let (Arg::Scalar(x), Arg::Scalar(y)) = (&a, &b) {
        return Ok(Arg::Scalar(f(x, y)));
    }
    let (sa, sb) = (shape(&a), shape(&b));
    let (rows, cols) = (sa.0.max(sb.0), sa.1.max(sb.1));
    if rows.saturating_mul(cols) > 1_000_000 {
        return Err(Unsupported("array too large".to_string()));
    }
    let item = |arg: &Arg, (h, w): (usize, usize), r: usize, c: usize| match arg {
        Arg::Scalar(v) => v.clone(),
        Arg::Range(values, _) => {
            let r = if h == 1 { 0 } else { r };
            let c = if w == 1 { 0 } else { c };
            if r < h && c < w {
                values[r * w + c].clone()
            } else {
                Value::Error("#N/A")
            }
        }
    };
    let mut out = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            out.push(f(&item(&a, sa, r, c), &item(&b, sb, r, c)));
        }
    }
    Ok(Arg::Range(out, cols))
}

#[cfg(test)]
mod tests;
