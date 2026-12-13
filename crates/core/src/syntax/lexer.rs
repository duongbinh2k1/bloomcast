//! Tokens of a tag's content.

use std::fmt;

use super::SyntaxError;
use super::ast::ArithOp;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Ident(String),
    Number(f64),
    Str(String),
    /// `@name`
    At(String),
    /// `../`
    Up,
    Dot,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Pipe,
    Colon,
    Assign,
    Coalesce,
    Op(super::ast::CompareOp),
    Arith(super::ast::ArithOp),
    End,
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Ident(name) => return write!(f, "\"{name}\""),
            Self::Number(n) => return write!(f, "\"{n}\""),
            Self::Str(_) => "a string",
            Self::At(name) => return write!(f, "\"@{name}\""),
            Self::Up => "\"../\"",
            Self::Dot => "\".\"",
            Self::LBracket => "\"[\"",
            Self::RBracket => "\"]\"",
            Self::LParen => "\"(\"",
            Self::RParen => "\")\"",
            Self::Pipe => "\"|\"",
            Self::Colon => "\":\"",
            Self::Assign => "\"=\"",
            Self::Coalesce => "\"??\"",
            Self::Op(op) => return write!(f, "\"{}\"", op.symbol()),
            Self::Arith(op) => return write!(f, "\"{}\"", op.symbol()),
            Self::End => "the end of the tag",
        };
        f.write_str(text)
    }
}

/// A token and the 0-based char index where it starts.
pub(super) type Spanned = (Token, usize);

pub(super) fn tokenize(chars: &[char], from: usize) -> Result<Vec<Spanned>, SyntaxError> {
    let mut lexer = Lexer {
        chars,
        at: from,
        tokens: Vec::new(),
    };
    lexer.run()?;
    Ok(lexer.tokens)
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    tokens: Vec<Spanned>,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn run(&mut self) -> Result<(), SyntaxError> {
        while let Some(c) = self.peek(0) {
            let start = self.at;
            if c.is_whitespace() {
                self.at += 1;
                continue;
            }
            let token = match c {
                '"' | '“' | '”' => self.string()?,
                '@' => {
                    self.at += 1;
                    Token::At(self.word())
                }
                '.' if self.peek(1) == Some('.') && self.peek(2) == Some('/') => {
                    self.fixed(3, Token::Up)
                }
                '.' => self.fixed(1, Token::Dot),
                '[' => self.fixed(1, Token::LBracket),
                ']' => self.fixed(1, Token::RBracket),
                '(' => self.fixed(1, Token::LParen),
                ')' => self.fixed(1, Token::RParen),
                '|' => self.fixed(1, Token::Pipe),
                ':' => self.fixed(1, Token::Colon),
                '?' if self.peek(1) == Some('?') => self.fixed(2, Token::Coalesce),
                '=' if self.peek(1) == Some('=') => {
                    self.fixed(2, Token::Op(super::ast::CompareOp::Eq))
                }
                '=' => self.fixed(1, Token::Assign),
                '!' if self.peek(1) == Some('=') => {
                    self.fixed(2, Token::Op(super::ast::CompareOp::Ne))
                }
                '>' if self.peek(1) == Some('=') => {
                    self.fixed(2, Token::Op(super::ast::CompareOp::Ge))
                }
                '>' => self.fixed(1, Token::Op(super::ast::CompareOp::Gt)),
                '<' if self.peek(1) == Some('=') => {
                    self.fixed(2, Token::Op(super::ast::CompareOp::Le))
                }
                '<' => self.fixed(1, Token::Op(super::ast::CompareOp::Lt)),
                // `-1` after an operator or at the start; `a -1` is a subtraction.
                '-' if self.peek(1).is_some_and(|d| d.is_ascii_digit()) && !self.after_value() => {
                    self.number()?
                }
                '-' => self.fixed(1, Token::Arith(ArithOp::Sub)),
                '+' => self.fixed(1, Token::Arith(ArithOp::Add)),
                '*' => self.fixed(1, Token::Arith(ArithOp::Mul)),
                '/' => self.fixed(1, Token::Arith(ArithOp::Div)),
                '%' => self.fixed(1, Token::Arith(ArithOp::Rem)),
                d if d.is_ascii_digit() => self.number()?,
                s if is_ident_start(s) => Token::Ident(self.word()),
                other => {
                    return Err(SyntaxError::new(
                        format!("unexpected character \"{other}\""),
                        start,
                    ));
                }
            };
            self.tokens.push((token, start));
        }
        self.tokens.push((Token::End, self.at));
        Ok(())
    }

    /// Whether the last token ends a value (so a `-` after it subtracts).
    fn after_value(&self) -> bool {
        matches!(
            self.tokens.last(),
            Some((
                Token::Ident(_)
                    | Token::Number(_)
                    | Token::Str(_)
                    | Token::At(_)
                    | Token::RParen
                    | Token::RBracket,
                _
            ))
        )
    }

    fn fixed(&mut self, len: usize, token: Token) -> Token {
        self.at += len;
        token
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while self.peek(0).is_some_and(is_ident) {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    fn number(&mut self) -> Result<Token, SyntaxError> {
        let start = self.at;
        if self.peek(0) == Some('-') {
            self.at += 1;
        }
        let digits = |l: &mut Self| {
            while l.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                l.at += 1;
            }
        };
        digits(self);
        if self.peek(0) == Some('.') && self.peek(1).is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
            digits(self);
        }
        let text: String = self.chars[start..self.at].iter().collect();
        text.parse()
            .map(Token::Number)
            .map_err(|_| SyntaxError::new(format!("invalid number \"{text}\""), start))
    }

    /// `"…"`, or Word's smart quotes `“…”`; `\"` and `\\` escape.
    fn string(&mut self) -> Result<Token, SyntaxError> {
        let start = self.at;
        let opener = self.chars[start];
        self.at += 1;
        let mut value = String::new();
        while let Some(c) = self.peek(0) {
            self.at += 1;
            let closes = if opener == '"' {
                c == '"'
            } else {
                matches!(c, '”' | '"')
            };
            if closes {
                return Ok(Token::Str(value));
            }
            if c == '\\'
                && let Some(next) = self.peek(0)
            {
                self.at += 1;
                value.push(next);
            } else {
                value.push(c);
            }
        }
        Err(SyntaxError::new("unterminated string", start))
    }
}
