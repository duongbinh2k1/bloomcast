//! Formatters applied with `|`. Locale-aware ones (`money`, `words`, `date`,
//! `number`) arrive in S6.

use serde_json::Value;

use super::eval::{Scope, is_truthy};
use crate::syntax::Filter;

/// Applies `filter` to `value` (`None`: missing). `Err` names an unsupported formatter.
pub(super) fn apply(
    scope: &Scope,
    filter: &Filter,
    value: Option<Value>,
) -> Result<Option<Value>, String> {
    let arg = |i: usize| {
        filter
            .args
            .get(i)
            .and_then(|a| scope.eval(a))
            .map(|v| v.into_owned())
    };
    let text = |value: &Option<Value>| value.as_ref().map(plain).unwrap_or_default();
    let string = |s: String| Ok(Some(Value::String(s)));
    match filter.name.as_str() {
        "upper" => string(text(&value).to_uppercase()),
        "lower" => string(text(&value).to_lowercase()),
        "trim" => string(text(&value).trim().to_string()),
        "title" => string(title(&text(&value))),
        "truncate" => {
            let limit = arg(0).and_then(|v| v.as_u64()).unwrap_or(u64::MAX);
            let limit = usize::try_from(limit).unwrap_or(usize::MAX);
            let s = text(&value);
            string(if s.chars().count() > limit {
                s.chars().take(limit).chain(['…']).collect()
            } else {
                s
            })
        }
        // Missing, null or empty → the argument.
        "default" => Ok(match value {
            Some(v) if !v.is_null() && v != "" => Some(v),
            _ => arg(0),
        }),
        "checkbox" => string(
            if value.as_ref().is_some_and(is_truthy) {
                "☒"
            } else {
                "☐"
            }
            .to_string(),
        ),
        other => Err(format!("formatter \"{other}\" is not implemented yet")),
    }
}

/// A scalar as text (arrays and objects as JSON).
pub(super) fn plain(value: &Value) -> String {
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
