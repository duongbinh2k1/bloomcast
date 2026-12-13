//! Checks data against the inferred `Shape` before rendering: the same
//! W101/W102 problems rendering would report (E011 in strict mode), each
//! with the JSON Pointer of the value, and including tags a condition
//! would skip with this data.

use serde_json::Value;

use super::Shape;
use super::json::Types;
use crate::Diagnostic;
use crate::format::date::DateTime;
use crate::format::decimal::Decimal;
use crate::render::data_diagnostic;

/// Where data problems are reported.
const DATA: &str = "data";

pub(crate) fn validate(root: &Shape, data: &Value, strict: bool) -> Vec<Diagnostic> {
    let mut check = Check {
        strict,
        diagnostics: Vec::new(),
    };
    check.value(root, data, &mut String::new());
    check.diagnostics
}

struct Check {
    strict: bool,
    diagnostics: Vec<Diagnostic>,
}

impl Check {
    fn report(&mut self, code: &'static str, pointer: &str, message: String) {
        let code = if self.strict { "E011" } else { code };
        let at = if pointer.is_empty() { "/" } else { pointer };
        self.diagnostics
            .push(data_diagnostic(DATA, code, format!("{at}: {message}")));
    }

    fn value(&mut self, shape: &Shape, value: &Value, pointer: &mut String) {
        if !self.fits(shape, value, pointer) {
            return;
        }
        match value {
            Value::Object(object) => {
                for (name, field) in &shape.fields {
                    let len = pointer.len();
                    pointer.push('/');
                    pointer.push_str(&name.replace('~', "~0").replace('/', "~1"));
                    match object.get(name) {
                        Some(child) => self.value(&field.shape, child, pointer),
                        None if field.required => {
                            self.report("W101", pointer, "missing from the data".into());
                        }
                        None => {}
                    }
                    pointer.truncate(len);
                }
            }
            Value::Array(items) => {
                if let Some(item) = &shape.items {
                    for (i, child) in items.iter().enumerate() {
                        let len = pointer.len();
                        pointer.push_str(&format!("/{i}"));
                        self.value(item, child, pointer);
                        pointer.truncate(len);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether the value has a type its uses accept; reports it if not.
    fn fits(&mut self, shape: &Shape, value: &Value, pointer: &str) -> bool {
        let types = shape.types();
        let (allowed, kind) = match value {
            Value::Null => (types.null, "null"),
            Value::Bool(_) => (types.boolean, "a boolean"),
            Value::Number(_) => (types.number, "a number"),
            Value::String(_) => (types.string, "text"),
            Value::Array(_) => (types.array, "a list"),
            Value::Object(_) => (types.object, "an object"),
        };
        if !allowed {
            let message = format!("expected {}, found {kind}", expected(types));
            self.report("W102", pointer, message);
            return false;
        }
        let text = match value {
            Value::String(text) => text,
            Value::Object(object) if shape.uses.image => {
                if !object.contains_key("data") && !object.contains_key("ref") {
                    let message = "an image needs \"data\" or \"ref\"".to_string();
                    self.report("W102", pointer, message);
                    return false;
                }
                return true;
            }
            _ => return true,
        };
        if shape.uses.number && Decimal::parse(text.trim()).is_none() {
            let message = format!("expected a number, found \"{text}\"");
            self.report("W102", pointer, message);
            return false;
        }
        if shape.uses.date
            && let Err(message) = DateTime::parse(text)
        {
            self.report("W102", pointer, message);
            return false;
        }
        true
    }
}

fn expected(types: Types) -> String {
    let names: Vec<&str> = [
        (types.string, "text"),
        (types.number, "a number"),
        (types.boolean, "a boolean"),
        (types.array, "a list"),
        (types.object, "an object"),
        (types.null, "null"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    match names.as_slice() {
        [] => "nothing".to_string(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}
