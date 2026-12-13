//! Tag AST. `Display` prints a canonical form that parses back to the same AST.

use std::fmt;

use serde::{Deserialize, Serialize};

/// One parsed tag (the text between the delimiters).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Tag {
    /// `{{expr | formatter:arg …}}`
    Output { expr: Expr, filters: Vec<Filter> },
    /// `{{#each list as |item index| scope="row"}}`
    Each {
        list: Expr,
        item: Option<String>,
        index: Option<String>,
        options: Vec<TagOption>,
    },
    /// `{{#if cond}}`, `{{#if cond scope="paragraph"}}`
    If { cond: Expr, options: Vec<TagOption> },
    /// `{{#unless cond}}`
    Unless { cond: Expr, options: Vec<TagOption> },
    /// `{{else if cond}}`
    ElseIf(Expr),
    /// `{{else}}`
    Else,
    /// `{{/each}}`, `{{/if}}`, `{{/unless}}`
    Close(BlockKind),
    /// `{{%path width="4cm"}}`; with `code`, `{{%qr path}}` or
    /// `{{%barcode path}}`: a picture drawn from the value's text.
    Image {
        path: Path,
        options: Vec<TagOption>,
        code: Option<crate::image::CodeKind>,
    },
    /// `{{~path}}` (rich text, v1)
    RichText(Path),
    /// `{{pagebreak}}`: a page break where the tag is.
    PageBreak,
    /// `{{> name}}`: the body of another template, inserted at compile time.
    Partial(String),
    /// `{{! … }}`
    Comment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    Each,
    If,
    Unless,
}

impl BlockKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Each => "each",
            Self::If => "if",
            Self::Unless => "unless",
        }
    }
}

/// `name:arg:arg` after a pipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub args: Vec<Expr>,
}

/// `name="value"` on a block or image tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagOption {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Literal(Literal),
    Path(Path),
    Not(Box<Expr>),
    /// `left ?? right`: `right` when `left` is null or missing.
    Coalesce(Box<Expr>, Box<Expr>),
    Compare(Box<Expr>, CompareOp, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    /// `left + right` and the other arithmetic operators, on exact decimals.
    Arith(Box<Expr>, ArithOp, Box<Expr>),
    /// `sum items "amount"`: a value computed over a list's items (or over
    /// a field of each item).
    Aggregate {
        func: Aggregate,
        list: Box<Expr>,
        field: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl ArithOp {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aggregate {
    Sum,
    Count,
    Min,
    Max,
    Avg,
}

impl Aggregate {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
            Self::Avg => "avg",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "sum" => Some(Self::Sum),
            "count" => Some(Self::Count),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            "avg" => Some(Self::Avg),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompareOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
}

impl CompareOp {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Lt => "<",
            Self::Le => "<=",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Literal {
    String(String),
    Number(f64),
    Bool(bool),
    Null,
}

/// A data path such as `customer.items[0].name`, `../company` or `@index`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Path {
    pub root: PathRoot,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathRoot {
    /// Current context (loop item or root).
    Current,
    /// `../` repeated n times.
    Parent(usize),
    /// `@root`
    Root,
    /// Loop variable: `@index`, `@number`, `@first`, `@last`, `@length`.
    Special(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Segment {
    Field(String),
    Index(usize),
}

impl Tag {
    /// `name="value"` options of a block opening or image tag.
    pub fn options(&self) -> &[TagOption] {
        match self {
            Self::Each { options, .. }
            | Self::If { options, .. }
            | Self::Unless { options, .. }
            | Self::Image { options, .. } => options,
            _ => &[],
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output { expr, filters } => {
                write!(f, "{expr}")?;
                filters
                    .iter()
                    .try_for_each(|filter| write!(f, " | {filter}"))
            }
            Self::Each {
                list,
                item,
                index,
                options,
            } => {
                write!(f, "#each {list}")?;
                if let Some(item) = item {
                    write!(f, " as |{item}")?;
                    if let Some(index) = index {
                        write!(f, " {index}")?;
                    }
                    write!(f, "|")?;
                }
                options.iter().try_for_each(|o| write!(f, " {o}"))
            }
            Self::If { cond, options } => {
                write!(f, "#if {cond}")?;
                options.iter().try_for_each(|o| write!(f, " {o}"))
            }
            Self::Unless { cond, options } => {
                write!(f, "#unless {cond}")?;
                options.iter().try_for_each(|o| write!(f, " {o}"))
            }
            Self::ElseIf(cond) => write!(f, "else if {cond}"),
            Self::Else => write!(f, "else"),
            Self::Close(kind) => write!(f, "/{}", kind.name()),
            Self::Image {
                path,
                options,
                code,
            } => {
                match code {
                    Some(kind) => write!(f, "%{} {path}", kind.name())?,
                    None => write!(f, "%{path}")?,
                }
                options.iter().try_for_each(|o| write!(f, " {o}"))
            }
            Self::RichText(path) => write!(f, "~{path}"),
            Self::PageBreak => write!(f, "pagebreak"),
            Self::Partial(name) => write!(f, "> {name}"),
            Self::Comment => write!(f, "!"),
        }
    }
}

impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)?;
        self.args.iter().try_for_each(|arg| write!(f, ":{arg}"))
    }
}

impl fmt::Display for TagOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", self.name, Literal::String(self.value.clone()))
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(literal) => write!(f, "{literal}"),
            Self::Path(path) => write!(f, "{path}"),
            Self::Not(inner) => write!(f, "(not {inner})"),
            Self::Coalesce(l, r) => write!(f, "({l} ?? {r})"),
            Self::Compare(l, op, r) => write!(f, "({l} {} {r})", op.symbol()),
            Self::And(l, r) => write!(f, "({l} and {r})"),
            Self::Or(l, r) => write!(f, "({l} or {r})"),
            Self::Arith(l, op, r) => write!(f, "({l} {} {r})", op.symbol()),
            Self::Aggregate { func, list, field } => {
                write!(f, "({} {list}", func.name())?;
                if let Some(field) = field {
                    write!(f, " {}", Literal::String(field.clone()))?;
                }
                write!(f, ")")
            }
        }
    }
}

impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(s) => write!(f, "\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
            Self::Number(n) => write!(f, "{n}"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Null => write!(f, "null"),
        }
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut needs_dot = match &self.root {
            PathRoot::Current => false,
            PathRoot::Parent(n) => {
                write!(f, "{}", "../".repeat(*n))?;
                false
            }
            PathRoot::Root => {
                write!(f, "@root")?;
                true
            }
            PathRoot::Special(name) => {
                write!(f, "@{name}")?;
                true
            }
        };
        for segment in &self.segments {
            match segment {
                Segment::Field(name) if needs_dot => write!(f, ".{name}")?,
                Segment::Field(name) => write!(f, "{name}")?,
                Segment::Index(i) => write!(f, "[{i}]")?,
            }
            needs_dot = true;
        }
        Ok(())
    }
}
