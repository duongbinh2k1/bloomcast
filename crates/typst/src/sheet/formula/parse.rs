//! Formula text → expression tree: tokens, then a precedence parser.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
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

pub(super) fn tokenize(text: &str) -> Result<Vec<Tok>, Unsupported> {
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
            '{' => return Err(Unsupported("array constant {…}".to_string())),
            '[' | '@' => {
                return Err(Unsupported(
                    "table reference (Table[Column]) or external workbook".to_string(),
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
