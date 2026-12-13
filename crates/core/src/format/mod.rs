//! Formatters applied with `|` (`docs/en/guide/templates.md` §5): locale-aware
//! numbers, money, dates, Vietnamese number words, text helpers, and the
//! registry of formatters supplied by the host.

pub(crate) mod date;
pub(crate) mod decimal;
mod words;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde_json::Value;

pub(crate) use decimal::Decimal;

/// Built-in formatter names.
pub const BUILTIN_FORMATTERS: &[&str] = &[
    "money", "words", "date", "number", "upper", "lower", "title", "trim", "truncate", "default",
    "checkbox",
];
/// Most fraction digits `number:N` accepts.
const MAX_PLACES: u64 = 20;

/// Number, money and date conventions of a locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    tag: &'static str,
    decimal: char,
    group: char,
    currency: &'static str,
    date_format: &'static str,
    /// `$1.00` rather than `1,00 $`.
    symbol_first: bool,
}

const LOCALES: &[Locale] = &[
    Locale {
        tag: "vi-VN",
        decimal: ',',
        group: '.',
        currency: "VND",
        date_format: "DD/MM/YYYY",
        symbol_first: false,
    },
    Locale {
        tag: "en-US",
        decimal: '.',
        group: ',',
        currency: "USD",
        date_format: "MM/DD/YYYY",
        symbol_first: true,
    },
];

impl Locale {
    /// A supported locale (`vi-VN`, `en-US`), matched case-insensitively.
    pub fn from_tag(tag: &str) -> Option<Self> {
        LOCALES
            .iter()
            .find(|l| l.tag.eq_ignore_ascii_case(tag))
            .cloned()
    }

    pub fn tag(&self) -> &'static str {
        self.tag
    }
}

impl Default for Locale {
    fn default() -> Self {
        LOCALES[0].clone()
    }
}

/// (ISO code, fraction digits, symbol)
const CURRENCIES: &[(&str, usize, &str)] = &[
    ("VND", 0, "₫"),
    ("USD", 2, "$"),
    ("EUR", 2, "€"),
    ("GBP", 2, "£"),
    ("JPY", 0, "¥"),
    ("CNY", 2, "¥"),
    ("KRW", 0, "₩"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// No formatter with this name.
    Unknown(String),
    /// The value or an argument does not suit the formatter.
    Input(String),
}

/// A host formatter: gets the value (`None` when missing) and the evaluated
/// arguments; an `Err` message becomes a W102 warning (E011 in strict mode).
pub type FormatterFn = dyn Fn(Option<&Value>, &[Value]) -> Result<Value, String> + Send + Sync;

/// Formatters registered by the host. A host formatter with a built-in name
/// replaces the built-in one.
#[derive(Clone, Default)]
pub struct Formatters(BTreeMap<String, Arc<FormatterFn>>);

impl Formatters {
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        formatter: impl Fn(Option<&Value>, &[Value]) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        self.0.insert(name.into(), Arc::new(formatter));
    }

    pub fn get(&self, name: &str) -> Option<&FormatterFn> {
        self.0.get(name).map(AsRef::as_ref)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

impl fmt::Debug for Formatters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.names()).finish()
    }
}

/// Applies a built-in formatter. Locale formatters keep a missing or `null`
/// value missing (`Ok(None)`); text formatters treat it as `""`.
pub fn builtin(
    name: &str,
    value: Option<&Value>,
    args: &[Value],
    locale: &Locale,
) -> Result<Option<Value>, FormatError> {
    let text = || value.map(plain).unwrap_or_default();
    let string = |s: String| Ok(Some(Value::String(s)));
    let present = value.filter(|v| !v.is_null());
    match name {
        "upper" => string(text().to_uppercase()),
        "lower" => string(text().to_lowercase()),
        "trim" => string(text().trim().to_string()),
        "title" => string(title(&text())),
        "truncate" => string(truncate(&text(), args.first())),
        // Missing, null or empty → the argument.
        "default" => Ok(match present {
            Some(v) if v != "" => Some(v.clone()),
            _ => args.first().cloned(),
        }),
        "checkbox" => string(
            if value.is_some_and(is_truthy) {
                "☒"
            } else {
                "☐"
            }
            .to_string(),
        ),
        "money" | "number" | "date" | "words" => {
            let Some(value) = present else {
                return Ok(None);
            };
            let formatted = match name {
                "money" => money(value, args, locale),
                "number" => number(value, args, locale),
                "date" => date(value, args, locale),
                _ => number_words(value, args),
            };
            formatted.map(|s| Some(Value::String(s)))
        }
        other => Err(FormatError::Unknown(other.to_string())),
    }
}

/// Falsy: `null`, `false`, `0`, `""`, `[]`.
pub(crate) fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(_) => true,
    }
}

/// A value as text (`null` → `""`; arrays and objects as JSON).
pub(crate) fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = c.is_whitespace();
    }
    out
}

fn truncate(text: &str, limit: Option<&Value>) -> String {
    let limit = limit
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    match limit {
        Some(limit) if text.chars().count() > limit => {
            text.chars().take(limit).chain(['…']).collect()
        }
        _ => text.to_string(),
    }
}

fn decimal(name: &str, value: &Value) -> Result<Decimal, FormatError> {
    Decimal::from_value(value)
        .ok_or_else(|| FormatError::Input(format!("{name} expects a number, found {value}")))
}

fn string_arg<'a>(
    name: &str,
    args: &'a [Value],
    index: usize,
) -> Result<Option<&'a str>, FormatError> {
    match args.get(index) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => Err(FormatError::Input(format!(
            "{name}: argument {} must be text, found {other}",
            index + 1
        ))),
    }
}

fn signed(negative: bool, body: String) -> String {
    if negative { format!("-{body}") } else { body }
}

/// `number`, `number:2`: grouped digits; with places, rounded half away from zero.
fn number(value: &Value, args: &[Value], locale: &Locale) -> Result<String, FormatError> {
    let n = decimal("number", value)?;
    let n = match args.first() {
        None => n.trimmed(),
        Some(places) => match places.as_u64().filter(|p| *p <= MAX_PLACES) {
            Some(places) => n.round(usize::try_from(places).unwrap_or(0)),
            None => {
                return Err(FormatError::Input(format!(
                    "number: places must be a whole number from 0 to {MAX_PLACES}, found {places}"
                )));
            }
        },
    };
    Ok(signed(n.negative, n.grouped(locale.group, locale.decimal)))
}

/// `money`, `money:"USD"`, `money:"VND":"code"` (display: symbol, code, none).
fn money(value: &Value, args: &[Value], locale: &Locale) -> Result<String, FormatError> {
    let n = decimal("money", value)?;
    let code = string_arg("money", args, 0)?
        .unwrap_or(locale.currency)
        .to_ascii_uppercase();
    let (places, symbol) = CURRENCIES
        .iter()
        .find(|(c, _, _)| *c == code)
        .map_or((2, code.as_str()), |(_, places, symbol)| (*places, symbol));
    let n = n.round(places);
    let amount = n.grouped(locale.group, locale.decimal);
    let formatted = match string_arg("money", args, 1)?.unwrap_or("symbol") {
        "symbol" if locale.symbol_first => format!("{symbol}{amount}"),
        "symbol" => format!("{amount} {symbol}"),
        "code" => format!("{amount} {code}"),
        "none" => amount,
        other => {
            return Err(FormatError::Input(format!(
                "money: display must be \"symbol\", \"code\" or \"none\", found \"{other}\""
            )));
        }
    };
    Ok(signed(n.negative, formatted))
}

/// `date`, `date:"DD/MM/YYYY"`.
fn date(value: &Value, args: &[Value], locale: &Locale) -> Result<String, FormatError> {
    let Value::String(text) = value else {
        return Err(FormatError::Input(format!(
            "date expects text like YYYY-MM-DD, found {value}"
        )));
    };
    let parsed =
        date::DateTime::parse(text).map_err(|e| FormatError::Input(format!("date: {e}")))?;
    Ok(parsed.format(string_arg("date", args, 0)?.unwrap_or(locale.date_format)))
}

/// `words`, `words:"vi"`, `words:"vi":"đồng"`: capitalized, unit appended.
fn number_words(value: &Value, args: &[Value]) -> Result<String, FormatError> {
    let language = string_arg("words", args, 0)?.unwrap_or("vi");
    if !language.eq_ignore_ascii_case("vi") {
        return Err(FormatError::Input(format!(
            "words: only \"vi\" is supported, found \"{language}\""
        )));
    }
    let read = words::read(&decimal("words", value)?);
    let mut chars = read.chars();
    let mut out: String = chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(chars)
        .collect();
    if let Some(unit) = string_arg("words", args, 1)? {
        out.push(' ');
        out.push_str(unit);
    }
    Ok(out)
}

/// Reads a number (`"1005"`, `"-2.05"`) aloud in Vietnamese, lower case.
pub fn vi_words(number: &str) -> Result<String, FormatError> {
    Decimal::parse(number)
        .map(|n| words::read(&n))
        .ok_or_else(|| FormatError::Input(format!("not a number: \"{number}\"")))
}
