//! A `Shape` as JSON Schema (draft 2020-12).

use serde_json::{Map, Value, json};

use super::{Shape, Uses};

/// Text `money`, `number` and `words` read as a number (`format::Decimal`).
pub(super) const NUMBER_TEXT: &str = r"^\s*[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?\s*$";
/// The start of the ISO text `date` reads; the full check is `format::date`.
pub(super) const DATE_TEXT: &str = r"^\s*[0-9]{4}-[0-9]{2}-[0-9]{2}";

/// The JSON types a value may have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Types {
    pub string: bool,
    pub number: bool,
    pub boolean: bool,
    pub null: bool,
    pub array: bool,
    pub object: bool,
}

impl Types {
    const ANY: Self = Self {
        string: true,
        number: true,
        boolean: true,
        null: true,
        array: true,
        object: true,
    };

    fn and(self, other: Self) -> Self {
        Self {
            string: self.string && other.string,
            number: self.number && other.number,
            boolean: self.boolean && other.boolean,
            null: self.null && other.null,
            array: self.array && other.array,
            object: self.object && other.object,
        }
    }

    fn names(self) -> Vec<&'static str> {
        [
            (self.string, "string"),
            (self.number, "number"),
            (self.boolean, "boolean"),
            (self.array, "array"),
            (self.object, "object"),
            (self.null, "null"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect()
    }

    fn is_empty(self) -> bool {
        self.names().is_empty()
    }
}

impl Shape {
    /// The types every use of the value accepts. Uses that cannot agree
    /// (printing a value that also has fields) keep the types of the
    /// structure, which is what the template reads first.
    pub(super) fn types(&self) -> Types {
        let none = Types {
            string: false,
            number: false,
            boolean: false,
            null: false,
            array: false,
            object: false,
        };
        let Uses {
            printed,
            number,
            date,
            list,
            image,
            indexed,
        } = self.uses;
        let mut types = Types::ANY;
        let mut narrow = |on: bool, allowed: Types| {
            if on {
                types = types.and(allowed);
            }
        };
        let scalar = Types {
            string: true,
            number: true,
            boolean: true,
            null: true,
            ..none
        };
        narrow(printed, scalar);
        narrow(
            number,
            Types {
                string: true,
                number: true,
                null: true,
                ..none
            },
        );
        narrow(
            date,
            Types {
                string: true,
                null: true,
                ..none
            },
        );
        narrow(
            list || self.items.is_some(),
            Types {
                array: true,
                null: true,
                ..none
            },
        );
        narrow(
            image || !self.fields.is_empty(),
            Types {
                object: true,
                null: true,
                ..none
            },
        );
        if !types.is_empty() {
            // Reading a field of null reports the field missing.
            if indexed || self.fields.values().any(|f| f.required) {
                types.null = false;
            }
            return types;
        }
        if self.items.is_some() {
            Types {
                array: true,
                ..none
            }
        } else {
            Types {
                object: true,
                ..none
            }
        }
    }

    fn to_json(&self) -> Value {
        let mut schema = Map::new();
        let types = self.types();
        if types != Types::ANY {
            let names = types.names();
            schema.insert(
                "type".into(),
                if names.len() == 1 {
                    json!(names[0])
                } else {
                    json!(names)
                },
            );
        }
        if types.string {
            if self.uses.number {
                schema.insert("pattern".into(), json!(NUMBER_TEXT));
            } else if self.uses.date {
                schema.insert("pattern".into(), json!(DATE_TEXT));
                schema.insert(
                    "description".into(),
                    json!("A date: YYYY-MM-DD, optionally with a time"),
                );
            }
        }
        if self.uses.image {
            schema.insert(
                "description".into(),
                json!("An image: {\"data\": base64 or a data: URL} or {\"ref\": an id the host resolves}"),
            );
        }
        if types.object && !self.fields.is_empty() || self.uses.image {
            let mut properties = Map::new();
            let mut required = Vec::new();
            for (name, field) in &self.fields {
                properties.insert(name.clone(), field.shape.to_json());
                if field.required {
                    required.push(json!(name));
                }
            }
            if self.uses.image {
                properties
                    .entry("data")
                    .or_insert_with(|| json!({"type": "string"}));
                properties
                    .entry("ref")
                    .or_insert_with(|| json!({"type": "string"}));
            }
            schema.insert("properties".into(), Value::Object(properties));
            if self.uses.image {
                schema.insert(
                    "anyOf".into(),
                    json!([{"required": ["data"]}, {"required": ["ref"]}]),
                );
            }
            if !required.is_empty() {
                schema.insert("required".into(), Value::Array(required));
            }
        }
        if types.array
            && let Some(items) = &self.items
        {
            schema.insert("items".into(), items.to_json());
        }
        Value::Object(schema)
    }
}

/// The schema of the root data: always an object.
pub(crate) fn to_json_schema(root: &Shape) -> Value {
    let mut schema = match root.to_json() {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    schema.insert("type".into(), json!("object"));
    let mut out = Map::new();
    out.insert(
        "$schema".into(),
        json!("https://json-schema.org/draft/2020-12/schema"),
    );
    out.extend(schema);
    Value::Object(out)
}
