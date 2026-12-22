//! Formula text → expression tree: tokens, then a precedence parser.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Number(f64),
    Text(String),
    Error(&'static str),
    /// A reference, name or function name, with its sheet prefix.
    Word(Option<String>, String),
    /// An array constant: values row by row, and columns.
    Array(Vec<Value>, usize),
    Table(TableRef),
    Op(String),
    Open,
    Close,
    Comma,
    Colon,
    /// A space between two references: their intersection.
    Intersect,
}

const ERRORS: [&str; 7] = [
    "#DIV/0!", "#N/A", "#NAME?", "#NULL!", "#NUM!", "#REF!", "#VALUE!",
];

/// The error value (`#N/A`…) starting at `start`.
fn error_at(chars: &[char], start: usize) -> Option<&'static str> {
    let longest = ERRORS.iter().map(|e| e.len()).max().unwrap_or(0);
    let head: String = chars[start..(start + longest).min(chars.len())]
        .iter()
        .collect::<String>()
        .to_uppercase();
    ERRORS.iter().copied().find(|e| head.starts_with(e))
}

pub(super) fn tokenize(text: &str) -> Result<Vec<Tok>, Unsupported> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let bad = || Unsupported(format!("cannot read formula {text}"));
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\n' | '\r' | '\t' => {
                while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
                if ends_reference(out.last()) && chars.get(i).is_some_and(|&c| starts_reference(c))
                {
                    out.push(Tok::Intersect);
                }
            }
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
                let error = error_at(&chars, i).ok_or_else(bad)?;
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
            '{' => {
                let (array, next) = array(&chars, i).ok_or_else(bad)?;
                out.push(array);
                i = next;
            }
            '[' => {
                if external(&chars, i) {
                    return Err(Unsupported("reference to another workbook".to_string()));
                }
                let (table, next) = structured(&chars, i, None)?;
                out.push(Tok::Table(table));
                i = next;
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
                if name.starts_with('[') {
                    return Err(Unsupported("reference to another workbook".to_string()));
                }
                if chars.get(i) != Some(&'!') {
                    return Err(bad());
                }
                i += 1;
                if chars.get(i) == Some(&'#') {
                    // `'Old sheet'!#REF!`: the error alone.
                    continue;
                }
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
                // A whole-row range (`2:3`): row numbers are references.
                let row_part = s.bytes().all(|b| b.is_ascii_digit())
                    && (out.last() == Some(&Tok::Colon)
                        || chars.get(i) == Some(&':')
                            && chars
                                .get(i + 1)
                                .is_some_and(|c| c.is_ascii_digit() || *c == '$'));
                if row_part {
                    out.push(Tok::Word(None, s));
                    continue;
                }
                out.push(Tok::Number(s.parse().map_err(|_| bad())?));
            }
            _ => {
                let (w, next) = word(&chars, i);
                if w.is_empty() {
                    return Err(bad());
                }
                i = next;
                // `Jan:Mar!B2`: a run of sheets.
                let mut sheet = w;
                if chars.get(i) == Some(&':') {
                    let (last, next) = word(&chars, i + 1);
                    if !last.is_empty() && chars.get(next) == Some(&'!') {
                        sheet = format!("{sheet}:{last}");
                        i = next;
                    }
                }
                if chars.get(i) == Some(&'!') {
                    i += 1;
                    if chars.get(i) == Some(&'#') {
                        continue;
                    }
                    let (cell, next) = word(&chars, i);
                    out.push(Tok::Word(Some(sheet), cell));
                    i = next;
                } else if chars.get(i) == Some(&'[') {
                    let (table, next) = structured(&chars, i, Some(sheet))?;
                    out.push(Tok::Table(table));
                    i = next;
                } else {
                    out.push(Tok::Word(None, sheet));
                }
            }
        }
    }
    Ok(out)
}

/// Whether a token can end a reference, so a space after it may be the
/// intersection operator.
fn ends_reference(token: Option<&Tok>) -> bool {
    matches!(token, Some(Tok::Word(..) | Tok::Close | Tok::Table(_)))
}

/// Whether a character can start a reference after an intersection.
fn starts_reference(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '$' | '\'' | '(' | '_' | '[')
}

/// `[1]Sheet1!A1`: a reference to another workbook.
fn external(chars: &[char], start: usize) -> bool {
    let digits = chars[start + 1..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count();
    digits > 0 && chars.get(start + 1 + digits) == Some(&']')
}

/// `{1,2;"a",TRUE}` from its `{`: values row by row, `,` between
/// columns and `;` between rows.
fn array(chars: &[char], start: usize) -> Option<(Tok, usize)> {
    let mut i = start + 1;
    let mut values = Vec::new();
    let mut cols = None;
    let mut in_row = 0;
    loop {
        while chars.get(i) == Some(&' ') {
            i += 1;
        }
        let (value, next) = constant(chars, i)?;
        values.push(value);
        in_row += 1;
        i = next;
        while chars.get(i) == Some(&' ') {
            i += 1;
        }
        let end_row = |cols: &mut Option<usize>, n: usize| match *cols {
            None => {
                *cols = Some(n);
                true
            }
            Some(c) => c == n,
        };
        match chars.get(i)? {
            ',' => {}
            ';' => {
                if !end_row(&mut cols, in_row) {
                    return None;
                }
                in_row = 0;
            }
            '}' => {
                if !end_row(&mut cols, in_row) {
                    return None;
                }
                return Some((Tok::Array(values, cols?), i + 1));
            }
            _ => return None,
        }
        i += 1;
    }
}

/// One value of an array constant.
fn constant(chars: &[char], start: usize) -> Option<(Value, usize)> {
    let mut i = start;
    match chars.get(i)? {
        '"' => {
            let mut s = String::new();
            i += 1;
            loop {
                match chars.get(i)? {
                    '"' if chars.get(i + 1) == Some(&'"') => {
                        s.push('"');
                        i += 2;
                    }
                    '"' => return Some((Value::Text(s), i + 1)),
                    c => {
                        s.push(*c);
                        i += 1;
                    }
                }
            }
        }
        '#' => {
            let e = error_at(chars, i)?;
            Some((Value::Error(e), i + e.chars().count()))
        }
        c if c.is_ascii_alphabetic() => {
            let (w, next) = word(chars, i);
            match w.to_uppercase().as_str() {
                "TRUE" => Some((Value::Bool(true), next)),
                "FALSE" => Some((Value::Bool(false), next)),
                _ => None,
            }
        }
        _ => {
            let begin = i;
            if matches!(chars.get(i), Some('-' | '+')) {
                i += 1;
            }
            while chars
                .get(i)
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | 'E' | 'e'))
                || (matches!(chars.get(i), Some('-' | '+'))
                    && matches!(chars.get(i - 1), Some('E' | 'e')))
            {
                i += 1;
            }
            let text: String = chars[begin..i].iter().collect();
            Some((Value::Number(text.parse().ok()?), i))
        }
    }
}

/// A table reference from its `[`: `[Qty]`, `[@Qty]`, `[]`, `[#All]`,
/// `[[#Totals],[Qty]:[Price]]`, `[@[Unit price]]`. `'` escapes the next
/// character of a column name.
fn structured(
    chars: &[char],
    start: usize,
    table: Option<String>,
) -> Result<(TableRef, usize), Unsupported> {
    let bad = || {
        let text: String = chars.iter().collect();
        Unsupported(format!("table reference in {text}"))
    };
    let mut i = start + 1;
    let mut this_row = false;
    if chars.get(i) == Some(&'@') {
        this_row = true;
        i += 1;
    }
    let mut items = Vec::new();
    let mut range = false;
    if chars.get(i) == Some(&'[') {
        loop {
            while chars.get(i) == Some(&' ') {
                i += 1;
            }
            if chars.get(i) != Some(&'[') {
                return Err(bad());
            }
            let (name, next) = column_name(chars, i + 1).ok_or_else(bad)?;
            items.push(name);
            i = next;
            while chars.get(i) == Some(&' ') {
                i += 1;
            }
            match chars.get(i) {
                Some(',') => i += 1,
                Some(':') => {
                    range = true;
                    i += 1;
                }
                Some(']') => {
                    i += 1;
                    break;
                }
                _ => return Err(bad()),
            }
        }
    } else {
        let (name, next) = column_name(chars, i).ok_or_else(bad)?;
        if !name.is_empty() {
            items.push(name);
        }
        i = next;
    }
    let mut specials: Vec<String> = Vec::new();
    let mut columns = Vec::new();
    for item in items {
        if item.starts_with('#') {
            specials.push(item.to_lowercase());
        } else {
            columns.push(item);
        }
    }
    if this_row {
        specials.push("#this row".to_string());
    }
    specials.sort();
    let rows = match specials.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["#data"] => TableRows::Data,
        ["#all"] => TableRows::All,
        ["#headers"] => TableRows::Headers,
        ["#totals"] => TableRows::Totals,
        ["#this row"] => TableRows::ThisRow,
        ["#data", "#headers"] => TableRows::HeadersData,
        ["#data", "#totals"] => TableRows::DataTotals,
        _ => return Err(bad()),
    };
    let columns = match (columns.len(), range) {
        (0, _) => None,
        (1, false) => Some((columns[0].clone(), columns[0].clone())),
        (2, true) => Some((columns[0].clone(), columns[1].clone())),
        _ => return Err(bad()),
    };
    Ok((
        TableRef {
            table,
            rows,
            columns,
        },
        i,
    ))
}

/// A column name up to its unescaped `]`, and where the `]` ends.
fn column_name(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut i = start;
    loop {
        match chars.get(i)? {
            '\'' => {
                name.push(*chars.get(i + 1)?);
                i += 2;
            }
            ']' => return Some((name, i + 1)),
            '[' => return None,
            c => {
                name.push(*c);
                i += 1;
            }
        }
    }
}

pub(super) fn word(chars: &[char], start: usize) -> (String, usize) {
    let mut i = start;
    while i < chars.len()
        && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$' | '\\'))
    {
        i += 1;
    }
    (chars[start..i].iter().collect(), i)
}

pub(super) struct Parser<'a> {
    tokens: Vec<Tok>,
    at: usize,
    /// Rows and columns relative references move by (shared formulas,
    /// conditional formats).
    shift: (i64, i64),
    text: &'a str,
    /// Parentheses, calls and signs open around the current token.
    depth: usize,
}

/// Parentheses, calls and signs one inside the other at most (Excel
/// allows 64 levels of calls).
const MAX_NESTING: usize = 256;

/// Parses a formula (without the leading `=`), moving relative references
/// by `shift` (rows, columns).
pub fn parse(text: &str, shift: (i64, i64)) -> Result<Expr, Unsupported> {
    let mut parser = Parser {
        tokens: tokenize(text)?,
        at: 0,
        shift,
        text,
        depth: 0,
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
        if self.depth >= MAX_NESTING {
            return Err(Unsupported("formula nested too deeply".to_string()));
        }
        self.depth += 1;
        let expr = super::deeper(|| self.unary_here());
        self.depth -= 1;
        expr
    }

    fn unary_here(&mut self) -> Result<Expr, Unsupported> {
        if let Some(o) = self.op(&["-", "+"]) {
            self.at += 1;
            let inner = self.unary()?;
            return Ok(if o == "-" {
                Expr::Neg(Box::new(inner))
            } else {
                inner
            });
        }
        let mut expr = self.intersection()?;
        while self.op(&["%"]).is_some() {
            self.at += 1;
            expr = Expr::Percent(Box::new(expr));
        }
        Ok(expr)
    }

    /// References and the cells they share (`B2:D4 C3:E5`).
    fn intersection(&mut self) -> Result<Expr, Unsupported> {
        let mut expr = self.primary()?;
        while self.peek() == Some(&Tok::Intersect) {
            self.at += 1;
            let other = self.primary()?;
            expr = Expr::Intersect(Box::new(expr), Box::new(other));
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
                let first = self.comparison()?;
                let mut parts = vec![first];
                while self.peek() == Some(&Tok::Comma) {
                    self.at += 1;
                    parts.push(self.comparison()?);
                }
                if self.peek() != Some(&Tok::Close) {
                    return Err(self.bad());
                }
                self.at += 1;
                Ok(if parts.len() == 1 {
                    parts.remove(0)
                } else {
                    Expr::Union(parts)
                })
            }
            Tok::Word(sheet, word) => self.word(sheet, word),
            Tok::Array(values, cols) => Ok(Expr::Array(values, cols)),
            Tok::Table(table) => Ok(Expr::Table(table)),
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
            // A cell moved off the sheet (a shared or conditional formula
            // copied past its edge), which Excel wraps around.
            None if is_cell_address(&word) => {
                Err(Unsupported("a reference moved off the sheet".into()))
            }
            // A word that is no cell is a name (a column or row alone, as
            // `aaa`, too, as older files allow), maybe of one sheet.
            _ if is_name(&word) => Ok(Expr::Name { name: word, sheet }),
            _ => Err(self.bad()),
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

/// Whether a word is written as one cell (`B14`, `$B$14`), wherever that
/// cell is.
fn is_cell_address(word: &str) -> bool {
    let word = word.trim_start_matches('$');
    let letters = word
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(word.len());
    let digits = word[letters..].trim_start_matches('$');
    (1..=3).contains(&letters) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether a word can be a defined name: a letter, `_` or `\\` first.
fn is_name(word: &str) -> bool {
    word.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '\\')
}

pub(super) fn moved(n: u32, by: i64) -> Option<u32> {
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
