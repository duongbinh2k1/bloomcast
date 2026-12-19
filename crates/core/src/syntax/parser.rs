//! Recursive-descent parser for one tag's content.

use super::SyntaxError;
use super::ast::{
    Aggregate, ArithOp, BlockKind, Expr, Filter, Literal, Path, PathRoot, Segment, Tag, TagOption,
};
use super::lexer::{Spanned, Token, tokenize};

const SPECIAL_VARIABLES: &[&str] = &["index", "number", "first", "last", "length"];
const BLOCK_SCOPES: &[&str] = &["inline", "paragraph", "row", "table", "section", "slide"];
const EACH_OPTIONS: &[&str] = &["scope", "merge"];
const CONDITION_OPTIONS: &[&str] = &["scope"];
const IMAGE_OPTIONS: &[&str] = &["width", "height"];

/// Parses the text between the delimiters (`{{` and `}}` excluded).
pub fn parse_tag(source: &str) -> Result<Tag, SyntaxError> {
    let chars: Vec<char> = source.chars().collect();
    let Some(first) = chars.iter().position(|c| !c.is_whitespace()) else {
        return Err(SyntaxError::new("empty tag", 0));
    };
    let rest = first + 1;
    match chars[first] {
        '!' => Ok(Tag::Comment),
        '>' => partial(&chars, rest),
        '#' => Parser::new(&chars, rest)?.block_open(first),
        '/' => Parser::new(&chars, rest)?.block_close(first),
        '%' => Parser::new(&chars, rest)?.image(),
        '~' => Parser::new(&chars, rest)?.rich_text(),
        _ => Parser::new(&chars, first)?.output_or_else(),
    }
}

/// Longest sub-template name (the same rule as a stored template id).
pub const MAX_PARTIAL_NAME: usize = 64;

/// `{{> name}}`: letters, digits, `.`, `_`, `-`, starting with a letter or
/// digit, so a name can be a file name or a stored template id.
fn partial(chars: &[char], from: usize) -> Result<Tag, SyntaxError> {
    let text: String = chars[from..].iter().collect();
    let name = text.trim();
    let start = from + text.len() - text.trim_start().len();
    if name.is_empty() {
        return Err(SyntaxError::new(
            "expected a sub-template name after \">\"",
            from,
        ));
    }
    if let Some(bad) = name
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    {
        return Err(SyntaxError::new(
            format!(
                "a sub-template name has only letters, digits, '.', '_' and '-', found {:?}",
                bad.1
            ),
            start + name[..bad.0].chars().count(),
        ));
    }
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric()) || name.len() > MAX_PARTIAL_NAME {
        return Err(SyntaxError::new(
            format!(
                "a sub-template name starts with a letter or digit and has at most {MAX_PARTIAL_NAME} characters"
            ),
            start,
        ));
    }
    Ok(Tag::Partial(name.to_string()))
}

/// Operators (`and`, `+`, `not`, `sum`…) one tag may hold. Each makes the
/// expression a level deeper, and walking it (evaluating, printing,
/// dropping) recurses once a level: a template must not overflow the stack.
const MAX_OPERATORS: usize = 256;
/// Parentheses one inside another.
const MAX_PARENS: usize = 32;

struct Parser {
    tokens: Vec<Spanned>,
    at: usize,
    /// Operators met so far (see `MAX_OPERATORS`).
    operators: usize,
    /// Parentheses open at this point (see `MAX_PARENS`).
    parens: usize,
}

impl Parser {
    fn new(chars: &[char], from: usize) -> Result<Self, SyntaxError> {
        Ok(Self {
            tokens: tokenize(chars, from)?,
            at: 0,
            operators: 0,
            parens: 0,
        })
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn column(&self) -> usize {
        self.tokens[self.at].1
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.at].0.clone();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        token
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T, SyntaxError> {
        Err(SyntaxError::new(message, self.column()))
    }

    fn unexpected<T>(&self) -> Result<T, SyntaxError> {
        self.fail(format!("unexpected {}", self.peek()))
    }

    fn expect(&mut self, wanted: &Token, what: &str) -> Result<(), SyntaxError> {
        if self.peek() == wanted {
            self.bump();
            Ok(())
        } else {
            self.fail(format!("expected {what}, found {}", self.peek()))
        }
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Token::Ident(name) if name == word)
    }

    fn end(&self) -> Result<(), SyntaxError> {
        if *self.peek() == Token::End {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    fn finish<T>(&self, value: T) -> Result<T, SyntaxError> {
        self.end().map(|()| value)
    }

    // ---------- tags ----------

    fn output_or_else(mut self) -> Result<Tag, SyntaxError> {
        if self.is_word("else") {
            self.bump();
            if self.is_word("if") {
                self.bump();
                let cond = self.expr()?;
                return self.finish(Tag::ElseIf(cond));
            }
            return self.finish(Tag::Else);
        }
        // `{{pagebreak}}` alone; a field of that name is still reachable
        // as `{{@root.pagebreak}}` or with a formatter.
        if self.is_word("pagebreak")
            && self
                .tokens
                .get(self.at + 1)
                .is_some_and(|t| t.0 == Token::End)
        {
            return Ok(Tag::PageBreak);
        }
        let expr = self.expr()?;
        let mut filters = Vec::new();
        while *self.peek() == Token::Pipe {
            self.bump();
            filters.push(self.filter()?);
        }
        self.finish(Tag::Output { expr, filters })
    }

    fn filter(&mut self) -> Result<Filter, SyntaxError> {
        let Token::Ident(name) = self.peek().clone() else {
            return self.fail(format!("expected a formatter name, found {}", self.peek()));
        };
        self.bump();
        let mut args = Vec::new();
        while *self.peek() == Token::Colon {
            self.bump();
            if matches!(self.peek(), Token::End | Token::Pipe | Token::Colon) {
                return self.fail(format!("expected an argument, found {}", self.peek()));
            }
            args.push(self.primary()?);
        }
        Ok(Filter { name, args })
    }

    fn block_open(mut self, hash: usize) -> Result<Tag, SyntaxError> {
        let keyword = match self.peek() {
            Token::Ident(name) if self.column() == hash + 1 => name.clone(),
            _ => {
                return self.fail(format!(
                    "expected a block name after \"#\", found {}",
                    self.peek()
                ));
            }
        };
        self.bump();
        match keyword.as_str() {
            "each" => self.each(),
            "if" => {
                let cond = self.expr()?;
                let options = self.block_options(CONDITION_OPTIONS)?;
                self.finish(Tag::If { cond, options })
            }
            "unless" => {
                let cond = self.expr()?;
                let options = self.block_options(CONDITION_OPTIONS)?;
                self.finish(Tag::Unless { cond, options })
            }
            other => Err(SyntaxError::new(
                format!("unknown block \"#{other}\" (use #each, #if or #unless)"),
                hash,
            )),
        }
    }

    fn each(mut self) -> Result<Tag, SyntaxError> {
        let list = self.expr()?;
        let (mut item, mut index) = (None, None);
        if self.is_word("as") {
            self.bump();
            self.expect(&Token::Pipe, "\"|\"")?;
            item = Some(self.ident("a loop variable name")?);
            if let Token::Ident(name) = self.peek().clone() {
                self.bump();
                index = Some(name);
            }
            self.expect(&Token::Pipe, "\"|\"")?;
        }
        let options = self.block_options(EACH_OPTIONS)?;
        self.finish(Tag::Each {
            list,
            item,
            index,
            options,
        })
    }

    fn block_close(mut self, slash: usize) -> Result<Tag, SyntaxError> {
        let kind = match self.peek() {
            Token::Ident(name) if self.column() == slash + 1 => match name.as_str() {
                "each" => BlockKind::Each,
                "if" => BlockKind::If,
                "unless" => BlockKind::Unless,
                other => {
                    return Err(SyntaxError::new(
                        format!("unknown block \"/{other}\""),
                        slash,
                    ));
                }
            },
            _ => {
                return self.fail(format!(
                    "expected a block name after \"/\", found {}",
                    self.peek()
                ));
            }
        };
        self.bump();
        self.finish(Tag::Close(kind))
    }

    fn image(mut self) -> Result<Tag, SyntaxError> {
        let mut path = self.path()?;
        // `{{%qr x}}`: a code kind followed by a path (not by `name=`).
        let kind = match path.segments.as_slice() {
            [Segment::Field(name)] if path.root == PathRoot::Current => {
                crate::image::CodeKind::from_name(name)
            }
            _ => None,
        };
        let followed_by_path = !matches!(self.peek(), Token::End)
            && !self
                .tokens
                .get(self.at + 1)
                .is_some_and(|t| t.0 == Token::Assign);
        let code = kind.filter(|_| followed_by_path);
        if code.is_some() {
            path = self.path()?;
        }
        let allowed: Vec<&str> = IMAGE_OPTIONS
            .iter()
            .chain(code.map_or(&[][..], |k| k.extra_options()))
            .copied()
            .collect();
        let options = self.options(&allowed)?;
        let sizes: Vec<TagOption> = options
            .iter()
            .filter(|o| IMAGE_OPTIONS.contains(&o.name.as_str()))
            .cloned()
            .collect();
        if let Err(message) = crate::image::Size::from_options(&sizes) {
            return self.fail(message);
        }
        if let Some(Err(message)) = code.map(|k| k.check(&options)) {
            return self.fail(message);
        }
        self.finish(Tag::Image {
            path,
            options,
            code,
        })
    }

    fn rich_text(mut self) -> Result<Tag, SyntaxError> {
        let path = self.path()?;
        self.finish(Tag::RichText(path))
    }

    /// `name="value"` pairs until the end of the tag.
    fn options(&mut self, allowed: &[&str]) -> Result<Vec<TagOption>, SyntaxError> {
        let mut options = Vec::new();
        while let Token::Ident(name) = self.peek().clone() {
            if !allowed.contains(&name.as_str()) {
                return self.fail(format!(
                    "unknown option \"{name}\" (allowed: {})",
                    allowed.join(", ")
                ));
            }
            self.bump();
            self.expect(&Token::Assign, "\"=\"")?;
            let Token::Str(value) = self.peek().clone() else {
                return self.fail(format!("expected a string, found {}", self.peek()));
            };
            self.bump();
            options.push(TagOption { name, value });
        }
        Ok(options)
    }

    /// Options of a block opening tag, with `scope` checked.
    fn block_options(&mut self, allowed: &[&str]) -> Result<Vec<TagOption>, SyntaxError> {
        let options = self.options(allowed)?;
        if let Some(scope) = options.iter().find(|o| o.name == "scope")
            && !BLOCK_SCOPES.contains(&scope.value.as_str())
        {
            return self.fail(format!(
                "scope must be one of {}, found \"{}\"",
                BLOCK_SCOPES.join(", "),
                scope.value
            ));
        }
        Ok(options)
    }

    fn ident(&mut self, what: &str) -> Result<String, SyntaxError> {
        match self.peek().clone() {
            Token::Ident(name) => {
                self.bump();
                Ok(name)
            }
            other => self.fail(format!("expected {what}, found {other}")),
        }
    }

    // ---------- expressions: or < and < not < comparison < ?? < primary ----------

    /// Counts an operator, failing past `MAX_OPERATORS`.
    fn operator(&mut self) -> Result<(), SyntaxError> {
        self.operators += 1;
        if self.operators > MAX_OPERATORS {
            return self.fail(format!(
                "expression has more than {MAX_OPERATORS} operators"
            ));
        }
        Ok(())
    }

    fn expr(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.and()?;
        while self.is_word("or") {
            self.bump();
            self.operator()?;
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.not()?;
        while self.is_word("and") {
            self.bump();
            self.operator()?;
            left = Expr::And(Box::new(left), Box::new(self.not()?));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, SyntaxError> {
        if self.is_word("not") {
            self.bump();
            self.operator()?;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, SyntaxError> {
        let left = self.coalesce()?;
        if let Token::Op(op) = *self.peek() {
            self.bump();
            self.operator()?;
            return Ok(Expr::Compare(
                Box::new(left),
                op,
                Box::new(self.coalesce()?),
            ));
        }
        Ok(left)
    }

    fn coalesce(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.additive()?;
        while *self.peek() == Token::Coalesce {
            self.bump();
            self.operator()?;
            left = Expr::Coalesce(Box::new(left), Box::new(self.additive()?));
        }
        Ok(left)
    }

    fn additive(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.multiplicative()?;
        while let Token::Arith(op @ (ArithOp::Add | ArithOp::Sub)) = *self.peek() {
            self.bump();
            self.operator()?;
            left = Expr::Arith(Box::new(left), op, Box::new(self.multiplicative()?));
        }
        Ok(left)
    }

    fn multiplicative(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.primary()?;
        while let Token::Arith(op @ (ArithOp::Mul | ArithOp::Div | ArithOp::Rem)) = *self.peek() {
            self.bump();
            self.operator()?;
            left = Expr::Arith(Box::new(left), op, Box::new(self.primary()?));
        }
        Ok(left)
    }

    /// `sum items "amount"` when an aggregate's name is followed by a
    /// value; a field named `sum` stays a field (`{{sum}}`, `{{sum | money}}`).
    fn aggregate(&mut self) -> Result<Option<Expr>, SyntaxError> {
        let Token::Ident(name) = self.peek() else {
            return Ok(None);
        };
        let Some(func) = Aggregate::from_name(name) else {
            return Ok(None);
        };
        let starts_value = matches!(
            self.tokens.get(self.at + 1).map(|t| &t.0),
            Some(Token::Ident(_) | Token::At(_) | Token::Up | Token::LParen)
        );
        if !starts_value {
            return Ok(None);
        }
        self.bump();
        self.operator()?;
        let list = self.primary()?;
        let field = match self.peek().clone() {
            Token::Str(field) => {
                self.bump();
                Some(field)
            }
            _ => None,
        };
        if func != Aggregate::Count && field.as_deref().is_some_and(str::is_empty) {
            return self.fail("expected a field name, found an empty string");
        }
        Ok(Some(Expr::Aggregate {
            func,
            list: Box::new(list),
            field,
        }))
    }

    fn primary(&mut self) -> Result<Expr, SyntaxError> {
        let literal = match self.peek() {
            Token::Str(s) => Some(Literal::String(s.clone())),
            Token::Number(n) => Some(Literal::Number(*n)),
            Token::Ident(w) if w == "true" => Some(Literal::Bool(true)),
            Token::Ident(w) if w == "false" => Some(Literal::Bool(false)),
            Token::Ident(w) if w == "null" => Some(Literal::Null),
            _ => None,
        };
        if let Some(literal) = literal {
            self.bump();
            return Ok(Expr::Literal(literal));
        }
        if let Some(aggregate) = self.aggregate()? {
            return Ok(aggregate);
        }
        match self.peek() {
            Token::LParen => {
                self.bump();
                if self.parens == MAX_PARENS {
                    return self.fail(format!(
                        "more than {MAX_PARENS} parentheses one inside another"
                    ));
                }
                self.parens += 1;
                let inner = self.expr()?;
                self.parens -= 1;
                self.expect(&Token::RParen, "\")\"")?;
                Ok(inner)
            }
            Token::Ident(w) if matches!(w.as_str(), "and" | "or" | "not") => {
                self.fail(format!("expected an expression, found {}", self.peek()))
            }
            Token::Ident(_) | Token::At(_) | Token::Up => self.path().map(Expr::Path),
            other => self.fail(format!("expected an expression, found {other}")),
        }
    }

    fn path(&mut self) -> Result<Path, SyntaxError> {
        let root = match self.peek().clone() {
            Token::At(name) if name == "root" => {
                self.bump();
                PathRoot::Root
            }
            Token::At(name) if SPECIAL_VARIABLES.contains(&name.as_str()) => {
                self.bump();
                return Ok(Path {
                    root: PathRoot::Special(name),
                    segments: Vec::new(),
                });
            }
            Token::At(name) => return self.fail(format!("unknown special variable \"@{name}\"")),
            Token::Up => {
                let mut levels = 0;
                while *self.peek() == Token::Up {
                    self.bump();
                    levels += 1;
                }
                PathRoot::Parent(levels)
            }
            _ => PathRoot::Current,
        };
        let mut segments = Vec::new();
        if root != PathRoot::Root {
            segments.push(Segment::Field(self.ident("a field name")?));
        }
        loop {
            match self.peek() {
                Token::Dot => {
                    self.bump();
                    segments.push(Segment::Field(self.ident("a field name")?));
                }
                Token::LBracket if !segments.is_empty() => {
                    self.bump();
                    let index = match *self.peek() {
                        Token::Number(n)
                            if n >= 0.0 && n.fract() == 0.0 && n <= u32::MAX as f64 =>
                        {
                            n as usize
                        }
                        _ => {
                            return self
                                .fail(format!("expected an array index, found {}", self.peek()));
                        }
                    };
                    self.bump();
                    self.expect(&Token::RBracket, "\"]\"")?;
                    segments.push(Segment::Index(index));
                }
                _ => return Ok(Path { root, segments }),
            }
        }
    }
}
