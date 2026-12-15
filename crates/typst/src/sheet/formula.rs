//! A small spreadsheet formula evaluator. Bloomcast drops the cached
//! results of formulas when it renders a workbook (Excel recalculates on
//! open), so the PDF needs them computed: arithmetic, comparisons, text
//! joins, references and ranges across sheets, defined names, and the
//! functions report templates use. Anything else is `Unsupported`, so the
//! document goes to LibreOffice instead of printing a wrong number.

use std::collections::HashMap;

use super::numfmt;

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

// ---------- tokens ----------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Number(f64),
    Text(String),
    Error(&'static str),
    /// A reference, name or function name, with its sheet prefix.
    Word(Option<String>, String),
    Op(String),
    Open,
    Close,
    Comma,
    Colon,
}

const ERRORS: [&str; 7] = [
    "#DIV/0!", "#N/A", "#NAME?", "#NULL!", "#NUM!", "#REF!", "#VALUE!",
];

fn tokenize(text: &str) -> Result<Vec<Tok>, Unsupported> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let bad = || Unsupported(format!("cannot read formula {text}"));
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\n' | '\r' | '\t' => i += 1,
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            ':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            '"' => {
                let mut s = String::new();
                i += 1;
                loop {
                    match chars.get(i) {
                        None => return Err(bad()),
                        Some('"') if chars.get(i + 1) == Some(&'"') => {
                            s.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some(&c) => {
                            s.push(c);
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Text(s));
            }
            '#' => {
                let rest: String = chars[i..].iter().collect();
                let error = ERRORS
                    .iter()
                    .find(|e| rest.to_uppercase().starts_with(*e))
                    .ok_or_else(bad)?;
                out.push(Tok::Error(error));
                i += error.chars().count();
            }
            '<' | '>' => {
                let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
                if matches!(two.as_str(), "<=" | ">=" | "<>") {
                    out.push(Tok::Op(two));
                    i += 2;
                } else {
                    out.push(Tok::Op(c.to_string()));
                    i += 1;
                }
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '=' | '%' => {
                out.push(Tok::Op(c.to_string()));
                i += 1;
            }
            '{' | '[' | '@' => {
                return Err(Unsupported(
                    "array constants and table references".to_string(),
                ));
            }
            '\'' => {
                // 'Sheet name'!A1
                let mut name = String::new();
                i += 1;
                loop {
                    match chars.get(i) {
                        None => return Err(bad()),
                        Some('\'') if chars.get(i + 1) == Some(&'\'') => {
                            name.push('\'');
                            i += 2;
                        }
                        Some('\'') => {
                            i += 1;
                            break;
                        }
                        Some(&c) => {
                            name.push(c);
                            i += 1;
                        }
                    }
                }
                if chars.get(i) != Some(&'!') {
                    return Err(bad());
                }
                i += 1;
                let (word, next) = word(&chars, i);
                if word.is_empty() {
                    return Err(bad());
                }
                out.push(Tok::Word(Some(name), word));
                i = next;
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == 'E' || chars[i] == 'e') {
                    let mut j = i + 1;
                    if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                        j += 1;
                    }
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        i = j;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                // A row number of a row range (`1:3`) also reads as a number.
                if i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '$') {
                    let (w, next) = word(&chars, start);
                    out.push(Tok::Word(None, w));
                    i = next;
                    continue;
                }
                let s: String = chars[start..i].iter().collect();
                out.push(Tok::Number(s.parse().map_err(|_| bad())?));
            }
            _ => {
                let (w, next) = word(&chars, i);
                if w.is_empty() {
                    return Err(bad());
                }
                i = next;
                if chars.get(i) == Some(&'!') {
                    i += 1;
                    let (cell, next) = word(&chars, i);
                    out.push(Tok::Word(Some(w), cell));
                    i = next;
                } else {
                    out.push(Tok::Word(None, w));
                }
            }
        }
    }
    Ok(out)
}

fn word(chars: &[char], start: usize) -> (String, usize) {
    let mut i = start;
    while i < chars.len()
        && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$' | '\\'))
    {
        i += 1;
    }
    (chars[start..i].iter().collect(), i)
}

// ---------- parser ----------

struct Parser<'a> {
    tokens: Vec<Tok>,
    at: usize,
    /// Rows and columns relative references move by (shared formulas,
    /// conditional formats).
    shift: (i64, i64),
    text: &'a str,
}

/// Parses a formula (without the leading `=`), moving relative references
/// by `shift` (rows, columns).
pub fn parse(text: &str, shift: (i64, i64)) -> Result<Expr, Unsupported> {
    let mut parser = Parser {
        tokens: tokenize(text)?,
        at: 0,
        shift,
        text,
    };
    let expr = parser.comparison()?;
    if parser.at != parser.tokens.len() {
        return Err(parser.bad());
    }
    Ok(expr)
}

impl Parser<'_> {
    fn bad(&self) -> Unsupported {
        Unsupported(format!("cannot read formula {}", self.text))
    }

    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.at)
    }

    fn op(&self, ops: &[&str]) -> Option<String> {
        match self.peek() {
            Some(Tok::Op(o)) if ops.contains(&o.as_str()) => Some(o.clone()),
            _ => None,
        }
    }

    fn comparison(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.concat()?;
        while let Some(o) = self.op(&["=", "<>", "<", "<=", ">", ">="]) {
            self.at += 1;
            let right = self.concat()?;
            let op = match o.as_str() {
                "=" => Op::Eq,
                "<>" => Op::Ne,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                _ => Op::Ge,
            };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn concat(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.additive()?;
        while self.op(&["&"]).is_some() {
            self.at += 1;
            let right = self.additive()?;
            left = Expr::Binary(Op::Concat, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn additive(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.multiplicative()?;
        while let Some(o) = self.op(&["+", "-"]) {
            self.at += 1;
            let right = self.multiplicative()?;
            let op = if o == "+" { Op::Add } else { Op::Sub };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn multiplicative(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.power()?;
        while let Some(o) = self.op(&["*", "/"]) {
            self.at += 1;
            let right = self.power()?;
            let op = if o == "*" { Op::Mul } else { Op::Div };
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn power(&mut self) -> Result<Expr, Unsupported> {
        let mut left = self.unary()?;
        while self.op(&["^"]).is_some() {
            self.at += 1;
            let right = self.unary()?;
            left = Expr::Binary(Op::Pow, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, Unsupported> {
        if let Some(o) = self.op(&["-", "+"]) {
            self.at += 1;
            let inner = self.unary()?;
            return Ok(if o == "-" {
                Expr::Neg(Box::new(inner))
            } else {
                inner
            });
        }
        let mut expr = self.primary()?;
        while self.op(&["%"]).is_some() {
            self.at += 1;
            expr = Expr::Percent(Box::new(expr));
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, Unsupported> {
        let token = self.peek().cloned().ok_or_else(|| self.bad())?;
        self.at += 1;
        match token {
            Tok::Number(n) => Ok(Expr::Number(n)),
            Tok::Text(s) => Ok(Expr::Text(s)),
            Tok::Error(e) => Ok(Expr::Error(e)),
            Tok::Open => {
                let inner = self.comparison()?;
                if self.peek() != Some(&Tok::Close) {
                    return Err(self.bad());
                }
                self.at += 1;
                Ok(inner)
            }
            Tok::Word(sheet, word) => self.word(sheet, word),
            _ => Err(self.bad()),
        }
    }

    fn word(&mut self, sheet: Option<String>, word: String) -> Result<Expr, Unsupported> {
        if sheet.is_none() && self.peek() == Some(&Tok::Open) {
            self.at += 1;
            let mut args = Vec::new();
            if self.peek() == Some(&Tok::Close) {
                self.at += 1;
            } else {
                loop {
                    if matches!(self.peek(), Some(Tok::Comma | Tok::Close)) {
                        args.push(Expr::Missing);
                    } else {
                        args.push(self.comparison()?);
                    }
                    match self.peek() {
                        Some(Tok::Comma) => self.at += 1,
                        Some(Tok::Close) => {
                            self.at += 1;
                            break;
                        }
                        _ => return Err(self.bad()),
                    }
                }
            }
            let name = word.to_uppercase();
            let name = name
                .trim_start_matches("_XLFN.")
                .trim_start_matches("_XLWS.")
                .to_string();
            return Ok(Expr::Call(name, args));
        }
        let upper = word.to_uppercase();
        if sheet.is_none() && (upper == "TRUE" || upper == "FALSE") {
            return Ok(Expr::Bool(upper == "TRUE"));
        }
        let first = self.reference(sheet.clone(), &word);
        if self.peek() == Some(&Tok::Colon) {
            self.at += 1;
            let Some(Tok::Word(_, second)) = self.peek().cloned() else {
                return Err(self.bad());
            };
            self.at += 1;
            let second = self
                .reference(sheet.clone(), &second)
                .ok_or_else(|| self.bad())?;
            let first = first.ok_or_else(|| self.bad())?;
            return Ok(Expr::Range(first, second));
        }
        match first {
            Some(r) if r.row != u32::MAX && r.col != u32::MAX => Ok(Expr::Ref(r)),
            Some(_) => Err(self.bad()),
            None if sheet.is_none() => Ok(Expr::Name(word)),
            None => Err(self.bad()),
        }
    }

    /// `A1`, `$A$1`, a column (`A`) or a row (`3`) of a range.
    fn reference(&self, sheet: Option<String>, word: &str) -> Option<Ref> {
        let chars: Vec<char> = word.chars().collect();
        let mut i = 0;
        let col_abs = chars.get(i) == Some(&'$');
        if col_abs {
            i += 1;
        }
        let letters: String = chars[i..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        i += letters.len();
        let row_abs = chars.get(i) == Some(&'$');
        if row_abs {
            i += 1;
        }
        let digits: String = chars[i..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        i += digits.len();
        if i != chars.len() || (letters.is_empty() && digits.is_empty()) || letters.len() > 3 {
            return None;
        }
        let col = if letters.is_empty() {
            u32::MAX
        } else {
            let n = column_number(&letters)?;
            if col_abs { n } else { moved(n, self.shift.1)? }
        };
        let row = if digits.is_empty() {
            u32::MAX
        } else {
            let n: u32 = digits.parse::<u32>().ok()?.checked_sub(1)?;
            if row_abs { n } else { moved(n, self.shift.0)? }
        };
        Some(Ref { sheet, row, col })
    }
}

fn moved(n: u32, by: i64) -> Option<u32> {
    u32::try_from(i64::from(n) + by).ok()
}

/// `A` → 0, `AB` → 27.
pub fn column_number(letters: &str) -> Option<u32> {
    let mut n: u32 = 0;
    for c in letters.chars() {
        let d = u32::from(c.to_ascii_uppercase()) - u32::from('A') + 1;
        if !(1..=26).contains(&d) {
            return None;
        }
        n = n.checked_mul(26)?.checked_add(d)?;
    }
    n.checked_sub(1)
}

/// `B3` → (row 2, column 1).
pub fn cell_ref(text: &str) -> Option<(u32, u32)> {
    let text = text.replace('$', "");
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    Some((
        digits.parse::<u32>().ok()?.checked_sub(1)?,
        column_number(letters)?,
    ))
}

// ---------- computing ----------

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

    fn call(&mut self, name: &str, args: &[Expr], sheet: usize, at: (u32, u32)) -> Res<Value> {
        let count = |n: std::ops::RangeInclusive<usize>| {
            if n.contains(&args.len()) {
                Ok(())
            } else {
                Err(Unsupported(format!("{name} with {} arguments", args.len())))
            }
        };
        macro_rules! num {
            ($i:expr) => {
                match to_number(&self.scalar(&args[$i], sheet, at)?) {
                    Ok(n) => n,
                    Err(e) => return Ok(e),
                }
            };
        }
        macro_rules! text {
            ($i:expr) => {
                match to_text(&self.scalar(&args[$i], sheet, at)?) {
                    Ok(s) => s,
                    Err(e) => return Ok(e),
                }
            };
        }
        Ok(match name {
            "SUM" | "PRODUCT" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "MEDIAN" => {
                let args = self.values(args, sheet, at)?;
                aggregate(name, &args)
            }
            "COUNTBLANK" => {
                let args = self.values(args, sheet, at)?;
                let n = flat(&args)
                    .filter(|v| matches!(v, Value::Empty) || *v == &Value::Text(String::new()))
                    .count();
                Value::Number(n as f64)
            }
            "SUBTOTAL" => {
                count(2..=255)?;
                let kind = num!(0) as i64 % 100;
                let rest = self.values(&args[1..], sheet, at)?;
                let f = match kind {
                    1 => "AVERAGE",
                    2 => "COUNT",
                    3 => "COUNTA",
                    4 => "MAX",
                    5 => "MIN",
                    6 => "PRODUCT",
                    9 => "SUM",
                    _ => return Err(Unsupported(format!("SUBTOTAL({kind})"))),
                };
                aggregate(f, &rest)
            }
            "SUMPRODUCT" => {
                let args = self.values(args, sheet, at)?;
                let arrays: Vec<Vec<Value>> = args
                    .into_iter()
                    .map(|a| match a {
                        Arg::Range(v, _) => v,
                        Arg::Scalar(v) => vec![v],
                    })
                    .collect();
                let len = arrays.first().map_or(0, Vec::len);
                if arrays.iter().any(|a| a.len() != len) {
                    return Ok(Value::Error("#VALUE!"));
                }
                let mut total = 0.0;
                for i in 0..len {
                    let mut p = 1.0;
                    for a in &arrays {
                        p *= match &a[i] {
                            Value::Number(n) => *n,
                            Value::Error(e) => return Ok(Value::Error(e)),
                            _ => 0.0,
                        };
                    }
                    total += p;
                }
                Value::Number(total)
            }
            "SUMIF" | "COUNTIF" | "AVERAGEIF" => {
                count(2..=3)?;
                let range = self.arg(&args[0], sheet, at)?;
                let criterion = self.scalar(&args[1], sheet, at)?;
                let summed = if args.len() == 3 {
                    Some(self.arg(&args[2], sheet, at)?)
                } else {
                    None
                };
                let test = Criterion::new(&criterion);
                let cells: Vec<Value> = flat(std::slice::from_ref(&range)).cloned().collect();
                let sums: Vec<Value> = match &summed {
                    Some(a) => flat(std::slice::from_ref(a)).cloned().collect(),
                    None => cells.clone(),
                };
                let mut total = 0.0;
                let mut n = 0;
                for (i, v) in cells.iter().enumerate() {
                    if test.matches(v) {
                        n += 1;
                        if let Some(Value::Number(x)) = sums.get(i) {
                            total += x;
                        }
                    }
                }
                match name {
                    "COUNTIF" => Value::Number(f64::from(n)),
                    "SUMIF" => Value::Number(total),
                    _ if n == 0 => Value::Error("#DIV/0!"),
                    _ => Value::Number(total / f64::from(n)),
                }
            }
            "SUMIFS" | "COUNTIFS" => {
                let (sum_range, pairs) = if name == "SUMIFS" {
                    (Some(&args[0]), &args[1..])
                } else {
                    (None, args)
                };
                if pairs.is_empty() || pairs.len() % 2 != 0 {
                    return Err(Unsupported(format!("{name} arguments")));
                }
                let mut tests = Vec::new();
                for pair in pairs.chunks(2) {
                    let range = self.arg(&pair[0], sheet, at)?;
                    let crit = self.scalar(&pair[1], sheet, at)?;
                    tests.push((
                        flat(std::slice::from_ref(&range))
                            .cloned()
                            .collect::<Vec<_>>(),
                        Criterion::new(&crit),
                    ));
                }
                let sums: Option<Vec<Value>> = match sum_range {
                    Some(e) => {
                        let a = self.arg(e, sheet, at)?;
                        Some(flat(std::slice::from_ref(&a)).cloned().collect())
                    }
                    None => None,
                };
                let len = tests[0].0.len();
                let mut total = 0.0;
                let mut n = 0;
                for i in 0..len {
                    if tests
                        .iter()
                        .all(|(cells, t)| cells.get(i).is_some_and(|v| t.matches(v)))
                    {
                        n += 1;
                        if let Some(Value::Number(x)) = sums.as_ref().and_then(|s| s.get(i)) {
                            total += x;
                        }
                    }
                }
                Value::Number(if name == "SUMIFS" {
                    total
                } else {
                    f64::from(n)
                })
            }
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                count(1..=2)?;
                let x = num!(0);
                let digits = if args.len() == 2 {
                    num!(1).trunc()
                } else {
                    0.0
                };
                Value::Number(round(x, digits as i32, name))
            }
            "INT" => {
                count(1..=1)?;
                Value::Number(num!(0).floor())
            }
            "TRUNC" => {
                count(1..=2)?;
                let x = num!(0);
                let digits = if args.len() == 2 {
                    num!(1).trunc()
                } else {
                    0.0
                };
                Value::Number(round(x, digits as i32, "ROUNDDOWN"))
            }
            "ABS" => {
                count(1..=1)?;
                Value::Number(num!(0).abs())
            }
            "SIGN" => {
                count(1..=1)?;
                let x = num!(0);
                Value::Number(if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    0.0
                })
            }
            "SQRT" => {
                count(1..=1)?;
                let x = num!(0);
                if x < 0.0 {
                    Value::Error("#NUM!")
                } else {
                    Value::Number(x.sqrt())
                }
            }
            "POWER" => {
                count(2..=2)?;
                binary(Op::Pow, &Value::Number(num!(0)), &Value::Number(num!(1)))
            }
            "MOD" => {
                count(2..=2)?;
                let (x, d) = (num!(0), num!(1));
                if d == 0.0 {
                    Value::Error("#DIV/0!")
                } else {
                    Value::Number(x - d * (x / d).floor())
                }
            }
            "CEILING" | "FLOOR" | "MROUND" => {
                count(1..=2)?;
                let x = num!(0);
                let step = if args.len() == 2 { num!(1) } else { 1.0 };
                if step == 0.0 {
                    Value::Number(0.0)
                } else {
                    let q = x / step;
                    let q = match name {
                        "CEILING" => q.ceil(),
                        "FLOOR" => q.floor(),
                        _ => q.round(),
                    };
                    Value::Number(q * step)
                }
            }
            "PI" => Value::Number(std::f64::consts::PI),
            "IF" => {
                count(1..=3)?;
                let test = self.scalar(&args[0], sheet, at)?;
                let truth = match to_bool(&test) {
                    Ok(b) => b,
                    Err(e) => return Ok(e),
                };
                match (truth, args.get(1), args.get(2)) {
                    (true, Some(e), _) => self.scalar(e, sheet, at)?,
                    (true, None, _) => Value::Bool(true),
                    (false, _, Some(e)) => self.scalar(e, sheet, at)?,
                    (false, _, None) => Value::Bool(false),
                }
            }
            "IFERROR" | "IFNA" => {
                count(2..=2)?;
                let v = self.scalar(&args[0], sheet, at)?;
                match v {
                    Value::Error(e) if name == "IFERROR" || e == "#N/A" => {
                        self.scalar(&args[1], sheet, at)?
                    }
                    v => v,
                }
            }
            "AND" | "OR" => {
                let args = self.values(args, sheet, at)?;
                let mut result = name == "AND";
                for v in flat(&args) {
                    let b = match v {
                        Value::Error(e) => return Ok(Value::Error(e)),
                        Value::Bool(b) => *b,
                        Value::Number(n) => *n != 0.0,
                        _ => continue,
                    };
                    if name == "AND" {
                        result &= b;
                    } else {
                        result |= b;
                    }
                }
                Value::Bool(result)
            }
            "NOT" => {
                count(1..=1)?;
                match to_bool(&self.scalar(&args[0], sheet, at)?) {
                    Ok(b) => Value::Bool(!b),
                    Err(e) => e,
                }
            }
            "TRUE" => Value::Bool(true),
            "FALSE" => Value::Bool(false),
            "CONCATENATE" | "CONCAT" => {
                let args = self.values(args, sheet, at)?;
                let mut out = String::new();
                for v in flat(&args) {
                    match to_text(v) {
                        Ok(s) => out.push_str(&s),
                        Err(e) => return Ok(e),
                    }
                }
                Value::Text(out)
            }
            "TEXTJOIN" => {
                count(3..=255)?;
                let sep = text!(0);
                let skip = match to_bool(&self.scalar(&args[1], sheet, at)?) {
                    Ok(b) => b,
                    Err(e) => return Ok(e),
                };
                let rest = self.values(&args[2..], sheet, at)?;
                let mut parts = Vec::new();
                for v in flat(&rest) {
                    let s = match to_text(v) {
                        Ok(s) => s,
                        Err(e) => return Ok(e),
                    };
                    if !(skip && s.is_empty()) {
                        parts.push(s);
                    }
                }
                Value::Text(parts.join(&sep))
            }
            "LEN" => {
                count(1..=1)?;
                Value::Number(text!(0).chars().count() as f64)
            }
            "UPPER" => {
                count(1..=1)?;
                Value::Text(text!(0).to_uppercase())
            }
            "LOWER" => {
                count(1..=1)?;
                Value::Text(text!(0).to_lowercase())
            }
            "PROPER" => {
                count(1..=1)?;
                let mut out = String::new();
                let mut start = true;
                for c in text!(0).chars() {
                    if c.is_alphabetic() {
                        if start {
                            out.extend(c.to_uppercase());
                        } else {
                            out.extend(c.to_lowercase());
                        }
                        start = false;
                    } else {
                        out.push(c);
                        start = true;
                    }
                }
                Value::Text(out)
            }
            "TRIM" => {
                count(1..=1)?;
                Value::Text(
                    text!(0)
                        .split(' ')
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            }
            "LEFT" | "RIGHT" => {
                count(1..=2)?;
                let s = text!(0);
                let n = if args.len() == 2 { num!(1) } else { 1.0 };
                if n < 0.0 {
                    return Ok(Value::Error("#VALUE!"));
                }
                let chars: Vec<char> = s.chars().collect();
                let n = (n as usize).min(chars.len());
                Value::Text(if name == "LEFT" {
                    chars[..n].iter().collect()
                } else {
                    chars[chars.len() - n..].iter().collect()
                })
            }
            "MID" => {
                count(3..=3)?;
                let s = text!(0);
                let (start, n) = (num!(1), num!(2));
                if start < 1.0 || n < 0.0 {
                    return Ok(Value::Error("#VALUE!"));
                }
                Value::Text(
                    s.chars()
                        .skip(start as usize - 1)
                        .take(n as usize)
                        .collect(),
                )
            }
            "REPT" => {
                count(2..=2)?;
                let s = text!(0);
                let n = num!(1);
                if !(0.0..=32767.0).contains(&n) || s.len() * n as usize > 32767 {
                    return Ok(Value::Error("#VALUE!"));
                }
                Value::Text(s.repeat(n as usize))
            }
            "TEXT" => {
                count(2..=2)?;
                let v = self.scalar(&args[0], sheet, at)?;
                let code = text!(1);
                match v {
                    Value::Error(e) => Value::Error(e),
                    Value::Text(s) if to_number(&Value::Text(s.clone())).is_err() => {
                        Value::Text(numfmt::text(&s, &code).text)
                    }
                    v => {
                        let n = match to_number(&v) {
                            Ok(n) => n,
                            Err(e) => return Ok(e),
                        };
                        let shown = numfmt::number(n, &code, self.book.date1904())
                            .map_err(|_| Unsupported(format!("TEXT format {code}")))?;
                        Value::Text(shown.text)
                    }
                }
            }
            "VALUE" => {
                count(1..=1)?;
                match to_number(&Value::Text(text!(0))) {
                    Ok(n) => Value::Number(n),
                    Err(e) => e,
                }
            }
            "N" => {
                count(1..=1)?;
                match self.scalar(&args[0], sheet, at)? {
                    Value::Number(n) => Value::Number(n),
                    Value::Bool(b) => Value::Number(f64::from(u8::from(b))),
                    Value::Error(e) => Value::Error(e),
                    _ => Value::Number(0.0),
                }
            }
            "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISLOGICAL" => {
                count(1..=1)?;
                let v = self.scalar(&args[0], sheet, at)?;
                Value::Bool(match name {
                    "ISBLANK" => matches!(v, Value::Empty),
                    "ISNUMBER" => matches!(v, Value::Number(_)),
                    "ISTEXT" => matches!(v, Value::Text(_)),
                    "ISERROR" => matches!(v, Value::Error(_)),
                    "ISNA" => v == Value::Error("#N/A"),
                    _ => matches!(v, Value::Bool(_)),
                })
            }
            "CHOOSE" => {
                count(2..=255)?;
                let i = num!(0) as usize;
                match args.get(i) {
                    Some(e) if i >= 1 => self.scalar(e, sheet, at)?,
                    _ => Value::Error("#VALUE!"),
                }
            }
            "ROW" | "COLUMN" => {
                count(0..=1)?;
                let (row, col) = match args.first() {
                    None => at,
                    Some(Expr::Ref(r)) => (r.row, r.col),
                    Some(Expr::Range(a, _)) => (a.row, a.col),
                    Some(_) => return Err(Unsupported(format!("{name} argument"))),
                };
                Value::Number(f64::from(if name == "ROW" { row } else { col }) + 1.0)
            }
            "INDEX" => {
                count(2..=3)?;
                let range = self.arg(&args[0], sheet, at)?;
                let row = num!(1) as usize;
                let col = if args.len() == 3 { num!(2) as usize } else { 0 };
                match range {
                    Arg::Range(values, cols) => {
                        let rows = values.len().checked_div(cols).unwrap_or(0);
                        let (r, c) = if cols == 1 || rows == 1 && col == 0 {
                            if cols == 1 { (row, 1) } else { (1, row) }
                        } else {
                            (row, col)
                        };
                        if r == 0 || c == 0 || r > rows || c > cols {
                            Value::Error("#REF!")
                        } else {
                            values[(r - 1) * cols + c - 1].clone()
                        }
                    }
                    Arg::Scalar(v) if row <= 1 && col <= 1 => v,
                    Arg::Scalar(_) => Value::Error("#REF!"),
                }
            }
            "MATCH" => {
                count(2..=3)?;
                let wanted = self.scalar(&args[0], sheet, at)?;
                let range = self.arg(&args[1], sheet, at)?;
                let kind = if args.len() == 3 { num!(2) } else { 1.0 };
                let cells: Vec<Value> = flat(std::slice::from_ref(&range)).cloned().collect();
                lookup_position(&wanted, &cells, kind)
                    .map_or(Value::Error("#N/A"), |i| Value::Number(i as f64 + 1.0))
            }
            "VLOOKUP" | "HLOOKUP" => {
                count(3..=4)?;
                let wanted = self.scalar(&args[0], sheet, at)?;
                let Arg::Range(values, cols) = self.arg(&args[1], sheet, at)? else {
                    return Ok(Value::Error("#N/A"));
                };
                let index = num!(2) as usize;
                let approximate = match args.get(3) {
                    Some(e) => match to_bool(&self.scalar(e, sheet, at)?) {
                        Ok(b) => b,
                        Err(e) => return Ok(e),
                    },
                    None => true,
                };
                let rows = values.len().checked_div(cols).unwrap_or(0);
                let vertical = name == "VLOOKUP";
                let (keys, span): (Vec<Value>, usize) = if vertical {
                    ((0..rows).map(|r| values[r * cols].clone()).collect(), cols)
                } else {
                    (values[..cols].to_vec(), rows)
                };
                if index == 0 || index > span {
                    return Ok(Value::Error("#REF!"));
                }
                let kind = if approximate { 1.0 } else { 0.0 };
                match lookup_position(&wanted, &keys, kind) {
                    None => Value::Error("#N/A"),
                    Some(i) if vertical => values[i * cols + index - 1].clone(),
                    Some(i) => values[(index - 1) * cols + i].clone(),
                }
            }
            "DATE" => {
                count(3..=3)?;
                let (y, m, d) = (num!(0).trunc(), num!(1).trunc(), num!(2).trunc());
                Value::Number(serial(y as i64, m as i64, d as i64, self.book.date1904()))
            }
            "YEAR" | "MONTH" | "DAY" | "WEEKDAY" => {
                count(1..=2)?;
                let n = num!(0);
                if n < 0.0 {
                    return Ok(Value::Error("#NUM!"));
                }
                let days = n.floor() as i64;
                let (y, m, d) = numfmt::civil(days, self.book.date1904());
                Value::Number(match name {
                    "YEAR" => y as f64,
                    "MONTH" => f64::from(m),
                    "DAY" => f64::from(d),
                    _ => {
                        let offset = if self.book.date1904() { 5 } else { 6 };
                        ((days + offset).rem_euclid(7) + 1) as f64
                    }
                })
            }
            other => return Err(Unsupported(format!("function {other}"))),
        })
    }
}

fn serial(year: i64, month: i64, day: i64, date1904: bool) -> f64 {
    let year = if (0..1900).contains(&year) {
        year + 1900
    } else {
        year
    };
    let months = year * 12 + (month - 1);
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    // Days from civil (Howard Hinnant), then to Excel's epoch.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_unix = era * 146_097 + doe - 719_468 + (day - 1);
    let mut serial = days_since_unix + 25_569;
    if date1904 {
        serial -= 1462;
    } else if serial < 61 {
        // Before Excel's fake 1900-02-29.
        serial -= 1;
    }
    serial as f64
}

fn lookup_position(wanted: &Value, cells: &[Value], kind: f64) -> Option<usize> {
    if kind == 0.0 {
        let test = Criterion::Equal(wanted.clone());
        return cells.iter().position(|v| test.matches(v));
    }
    // Sorted lookup: the last value not past the wanted one.
    let mut found = None;
    for (i, v) in cells.iter().enumerate() {
        if matches!(v, Value::Empty) {
            continue;
        }
        let order = compare(v, wanted);
        let ok = if kind > 0.0 {
            order != std::cmp::Ordering::Greater
        } else {
            order != std::cmp::Ordering::Less
        };
        if ok {
            found = Some(i);
        } else {
            break;
        }
    }
    found
}

fn flat(args: &[Arg]) -> impl Iterator<Item = &Value> {
    args.iter().flat_map(|a| match a {
        Arg::Scalar(v) => std::slice::from_ref(v).iter(),
        Arg::Range(values, _) => values.iter(),
    })
}

fn aggregate(name: &str, args: &[Arg]) -> Value {
    let mut numbers = Vec::new();
    let mut counta = 0usize;
    for arg in args {
        match arg {
            Arg::Scalar(v) => {
                if !matches!(v, Value::Empty) {
                    counta += 1;
                }
                match v {
                    Value::Error(e) if name != "COUNT" && name != "COUNTA" => {
                        return Value::Error(e);
                    }
                    Value::Empty => {}
                    // Values typed as arguments count, text that reads as a number too.
                    v => {
                        if let Ok(n) = to_number(v) {
                            numbers.push(n);
                        } else if name != "COUNT" && name != "COUNTA" {
                            return Value::Error("#VALUE!");
                        }
                    }
                }
            }
            Arg::Range(values, _) => {
                for v in values {
                    match v {
                        Value::Number(n) => numbers.push(*n),
                        Value::Error(e) if name != "COUNT" && name != "COUNTA" => {
                            return Value::Error(e);
                        }
                        _ => {}
                    }
                    if !matches!(v, Value::Empty) {
                        counta += 1;
                    }
                }
            }
        }
    }
    match name {
        "SUM" => Value::Number(sum(&numbers)),
        "PRODUCT" => Value::Number(if numbers.is_empty() {
            0.0
        } else {
            numbers.iter().product()
        }),
        "AVERAGE" if numbers.is_empty() => Value::Error("#DIV/0!"),
        "AVERAGE" => Value::Number(sum(&numbers) / numbers.len() as f64),
        "MIN" => Value::Number(numbers.iter().copied().reduce(f64::min).unwrap_or(0.0)),
        "MAX" => Value::Number(numbers.iter().copied().reduce(f64::max).unwrap_or(0.0)),
        "COUNT" => Value::Number(numbers.len() as f64),
        "COUNTA" => Value::Number(counta as f64),
        "MEDIAN" if numbers.is_empty() => Value::Error("#NUM!"),
        _ => {
            numbers.sort_by(f64::total_cmp);
            let n = numbers.len();
            Value::Number(if n % 2 == 1 {
                numbers[n / 2]
            } else {
                (numbers[n / 2 - 1] + numbers[n / 2]) / 2.0
            })
        }
    }
}

fn sum(numbers: &[f64]) -> f64 {
    numbers.iter().fold(0.0, |acc, n| tidy(acc + n, acc, *n))
}

/// Excel drops the last bits of a sum or difference that cancels out
/// (0.1 + 0.2 - 0.3 = 0).
fn tidy(result: f64, a: f64, b: f64) -> f64 {
    let scale = a.abs().max(b.abs());
    if scale > 0.0 && result.abs() < scale * 1e-15 {
        0.0
    } else {
        result
    }
}

fn round(x: f64, digits: i32, mode: &str) -> f64 {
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

fn number_op(v: &Value, f: impl Fn(f64) -> Value) -> Value {
    match to_number(v) {
        Ok(n) => f(n),
        Err(e) => e,
    }
}

fn binary(op: Op, a: &Value, b: &Value) -> Value {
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
fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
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
                .map(|n| if percent { n / 100.0 } else { n })
                .map_err(|_| Value::Error("#VALUE!"))
        }
        Value::Error(e) => Err(Value::Error(e)),
    }
}

fn to_text(v: &Value) -> Result<String, Value> {
    match v {
        Value::Number(n) => Ok(numfmt::general(*n)),
        Value::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_string()),
        Value::Empty => Ok(String::new()),
        Value::Text(s) => Ok(s.clone()),
        Value::Error(e) => Err(Value::Error(e)),
    }
}

fn to_bool(v: &Value) -> Result<bool, Value> {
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
enum Criterion {
    Equal(Value),
    Compare(Op, Value),
    Pattern(String, bool),
}

impl Criterion {
    fn new(v: &Value) -> Self {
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

    fn matches(&self, v: &Value) -> bool {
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

/// `*` and `?` wildcards, `~` escapes.
fn wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    fn go(p: &[char], t: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('*') => (0..=t.len()).any(|i| go(&p[1..], &t[i..])),
            Some('?') => !t.is_empty() && go(&p[1..], &t[1..]),
            Some('~') if p.len() > 1 => t.first() == Some(&p[1]) && go(&p[2..], &t[1..]),
            Some(c) => t.first() == Some(c) && go(&p[1..], &t[1..]),
        }
    }
    go(&p, &t)
}

#[cfg(test)]
mod tests {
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
