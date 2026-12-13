//! Applying a tag's `|` formatters: host formatters first, then built-ins.

use serde_json::Value;

use super::eval::Scope;
use crate::format::{self, FormatError, Formatters, Locale};
use crate::syntax::Filter;

pub(super) enum FilterError {
    /// Not a formatter bloomcast or the host knows (should not pass compilation).
    Unknown(String),
    /// The value does not suit the formatter: a data problem.
    Input(String),
}

pub(super) fn apply(
    scope: &Scope,
    filter: &Filter,
    value: Option<Value>,
    formatters: &Formatters,
    locale: &Locale,
) -> Result<Option<Value>, FilterError> {
    let args: Vec<Value> = filter
        .args
        .iter()
        .map(|a| scope.eval(a).map_or(Value::Null, |v| v.into_owned()))
        .collect();
    if let Some(custom) = formatters.get(&filter.name) {
        return custom(value.as_ref(), &args)
            .map(Some)
            .map_err(|message| FilterError::Input(format!("{}: {message}", filter.name)));
    }
    format::builtin(&filter.name, value.as_ref(), &args, locale).map_err(|e| match e {
        FormatError::Unknown(name) => FilterError::Unknown(name),
        FormatError::Input(message) => FilterError::Input(message),
    })
}
