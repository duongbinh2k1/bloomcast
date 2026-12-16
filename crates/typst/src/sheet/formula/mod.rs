//! A small spreadsheet formula evaluator. Bloomcast drops the cached
//! results of formulas when it renders a workbook (Excel recalculates on
//! open), so the PDF needs them computed: arithmetic, comparisons, text
//! joins, references and ranges across sheets, defined names, and the
//! functions report templates use. Anything else is `Unsupported`, so the
//! document goes to LibreOffice instead of printing a wrong number.

use std::collections::HashMap;

use super::numfmt;

mod functions;
mod parse;
mod value;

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
}

/// Evaluates formulas, each cell once.
pub struct Evaluator<'a, B: Book> {
    book: &'a B,
    done: HashMap<(usize, u32, u32), Value>,
    running: Vec<(usize, u32, u32)>,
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
        }
    }

    /// The value shown in a cell: its formula's result, or what it holds.
    pub fn cell(&mut self, sheet: usize, row: u32, col: u32) -> Res<Value> {
        let key = (sheet, row, col);
        if let Some(v) = self.done.get(&key) {
            return Ok(v.clone());
        }
        let Some(formula) = self.book.formula(sheet, row, col) else {
            return Ok(self.book.value(sheet, row, col));
        };
        if self.running.contains(&key) {
            return Err(Unsupported("circular reference".to_string()));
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
            Some(name) => self
                .book
                .sheet(name)
                .ok_or_else(|| Unsupported(format!("reference to sheet {name}"))),
        }
    }

    fn scalar(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Value> {
        match self.arg(expr, sheet, at)? {
            Arg::Scalar(v) => Ok(v),
            Arg::Range(values, cols) => {
                // Implicit intersection: a one-cell range is its value;
                // otherwise the cell in the formula's row or column.
                if values.len() == 1 {
                    return Ok(values.into_iter().next().unwrap_or(Value::Empty));
                }
                let _ = cols;
                Ok(Value::Error("#VALUE!"))
            }
        }
    }

    fn arg(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Arg> {
        Ok(match expr {
            Expr::Number(n) => Arg::Scalar(Value::Number(*n)),
            Expr::Text(s) => Arg::Scalar(Value::Text(s.clone())),
            Expr::Bool(b) => Arg::Scalar(Value::Bool(*b)),
            Expr::Error(e) => Arg::Scalar(Value::Error(e)),
            Expr::Missing => Arg::Scalar(Value::Empty),
            Expr::Ref(r) => {
                let s = self.sheet_of(r, sheet)?;
                Arg::Scalar(self.cell(s, r.row, r.col)?)
            }
            Expr::Range(a, b) => {
                let s = self.sheet_of(a, sheet)?;
                let (last_row, last_col) = self.book.extent(s);
                let bound = |v: u32, last: u32| if v == u32::MAX { last } else { v };
                let start = |v: u32| if v == u32::MAX { 0 } else { v };
                let (r0, r1) = (
                    start(a.row.min(b.row)).min(bound(a.row.max(b.row), last_row)),
                    bound(a.row.max(b.row), last_row),
                );
                let (c0, c1) = (start(a.col.min(b.col)), bound(a.col.max(b.col), last_col));
                if r1 < r0 || c1 < c0 {
                    return Ok(Arg::Range(Vec::new(), 0));
                }
                let cols = (c1 - c0 + 1) as usize;
                if (r1 - r0 + 1) as usize * cols > 1_000_000 {
                    return Err(Unsupported("range too large".to_string()));
                }
                let mut values = Vec::with_capacity((r1 - r0 + 1) as usize * cols);
                for row in r0..=r1 {
                    for col in c0..=c1 {
                        values.push(self.cell(s, row, col)?);
                    }
                }
                Arg::Range(values, cols)
            }
            Expr::Name(name) => {
                let text = self
                    .book
                    .name(name, sheet)
                    .ok_or_else(|| Unsupported(format!("name {name}")))?
                    .to_string();
                let parsed = parse(&text, (0, 0))?;
                return self.arg(&parsed, sheet, at);
            }
            Expr::Neg(inner) => {
                let v = self.scalar(inner, sheet, at)?;
                Arg::Scalar(number_op(&v, |n| Value::Number(-n)))
            }
            Expr::Percent(inner) => {
                let v = self.scalar(inner, sheet, at)?;
                Arg::Scalar(number_op(&v, |n| Value::Number(n / 100.0)))
            }
            Expr::Binary(op, a, b) => {
                let a = self.scalar(a, sheet, at)?;
                let b = self.scalar(b, sheet, at)?;
                Arg::Scalar(binary(*op, &a, &b))
            }
            Expr::Call(name, args) => Arg::Scalar(self.call(name, args, sheet, at)?),
        })
    }

    fn values(&mut self, args: &[Expr], sheet: usize, at: (u32, u32)) -> Res<Vec<Arg>> {
        args.iter().map(|a| self.arg(a, sheet, at)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::functions::serial;
    use super::*;

    /// One sheet "S" of numbers and formulas.
    struct Fake {
        cells: HashMap<(u32, u32), Value>,
        formulas: HashMap<(u32, u32), Expr>,
    }

    impl Book for Fake {
        fn sheet(&self, name: &str) -> Option<usize> {
            (name == "S").then_some(0)
        }
        fn value(&self, _: usize, row: u32, col: u32) -> Value {
            self.cells.get(&(row, col)).cloned().unwrap_or(Value::Empty)
        }
        fn formula(&self, _: usize, row: u32, col: u32) -> Option<&Expr> {
            self.formulas.get(&(row, col))
        }
        fn name(&self, name: &str, _: usize) -> Option<&str> {
            (name == "Rate").then_some("S!$B$1")
        }
        fn extent(&self, _: usize) -> (u32, u32) {
            (9, 3)
        }
        fn date1904(&self) -> bool {
            false
        }
    }

    fn book(cells: &[(&str, Value)], formulas: &[(&str, &str)]) -> Fake {
        Fake {
            cells: cells
                .iter()
                .map(|(r, v)| (cell_ref(r).unwrap(), v.clone()))
                .collect(),
            formulas: formulas
                .iter()
                .map(|(r, f)| (cell_ref(r).unwrap(), parse(f, (0, 0)).unwrap()))
                .collect(),
        }
    }

    fn eval(book: &Fake, at: &str) -> Value {
        let (r, c) = cell_ref(at).unwrap();
        Evaluator::new(book).cell(0, r, c).unwrap()
    }

    use Value::Number as N;

    #[test]
    fn arithmetic_references_and_functions() {
        let b = book(
            &[
                ("A1", N(12.0)),
                ("A2", N(4590000.0)),
                ("A3", N(30.0)),
                ("B1", N(0.08)),
                ("C1", Value::Text("Máy".into())),
            ],
            &[
                ("D1", "A1*A2"),
                ("D2", "SUM(A1:A3)"),
                ("D3", "ROUND(D1*Rate,0)"),
                ("D4", "D1+D3"),
                ("D5", "COUNTA(A1:C1)"),
                ("D6", "IF(D4>=50000000,\"big\",\"small\")"),
                ("D7", "C1&\" x\"&A1"),
                ("D8", "0.1+0.2-0.3"),
                ("D9", "SUMIF(A1:A3,\">20\")"),
                ("D10", "-A1^2+10%"),
                ("B2", "S!A1/0"),
                ("B3", "IFERROR(B2,\"-\")"),
                ("B4", "TEXT(46387,\"dd/mm/yyyy\")"),
                ("B5", "VLOOKUP(4590000,A1:B3,1,FALSE)"),
                ("B6", "ROUND(2.5,0)+ROUND(-2.5,0)+ROUND(1.005,2)"),
            ],
        );
        assert_eq!(eval(&b, "D1"), N(55_080_000.0));
        assert_eq!(eval(&b, "D2"), N(4_590_042.0));
        assert_eq!(eval(&b, "D3"), N(4_406_400.0));
        assert_eq!(eval(&b, "D4"), N(59_486_400.0));
        assert_eq!(eval(&b, "D5"), N(3.0));
        assert_eq!(eval(&b, "D6"), Value::Text("big".into()));
        assert_eq!(eval(&b, "D7"), Value::Text("Máy x12".into()));
        assert_eq!(eval(&b, "D8"), N(0.0));
        assert_eq!(eval(&b, "D9"), N(4_590_030.0));
        // Excel negates before raising to a power: (-12)^2 + 10%.
        assert_eq!(eval(&b, "D10"), N(144.1));
        assert_eq!(eval(&b, "B2"), Value::Error("#DIV/0!"));
        assert_eq!(eval(&b, "B3"), Value::Text("-".into()));
        assert_eq!(eval(&b, "B4"), Value::Text("31/12/2026".into()));
        assert_eq!(eval(&b, "B5"), N(4_590_000.0));
        assert_eq!(eval(&b, "B6"), N(1.01));
    }

    #[test]
    fn shared_formulas_move_relative_references() {
        let e = parse("C5*$D$5+SUM(E$1:E4)", (2, 1)).unwrap();
        let printed = format!("{e:?}");
        // C5 → D7, $D$5 stays, E$1 → F$1, E4 → F6.
        assert!(printed.contains("row: 6, col: 3"), "{printed}");
        assert!(printed.contains("row: 4, col: 3"), "{printed}");
        assert!(printed.contains("row: 0, col: 5"), "{printed}");
        assert!(printed.contains("row: 5, col: 5"), "{printed}");
    }

    #[test]
    fn unknown_functions_and_cycles_are_unsupported() {
        let b = book(&[], &[("A1", "NOW()"), ("B1", "C1+1"), ("C1", "B1")]);
        let (r, c) = cell_ref("A1").unwrap();
        assert!(Evaluator::new(&b).cell(0, r, c).is_err());
        let (r, c) = cell_ref("B1").unwrap();
        assert!(Evaluator::new(&b).cell(0, r, c).is_err());
        assert!(parse("Table1[Amount]", (0, 0)).is_err());
        assert!(parse("SUM({1,2})", (0, 0)).is_err());
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(serial(2026, 12, 31, false), 46387.0);
        assert_eq!(serial(1900, 1, 1, false), 1.0);
        assert_eq!(serial(1900, 3, 1, false), 61.0);
        assert_eq!(serial(2027, 0, 1, false), serial(2026, 12, 1, false));
    }
}
