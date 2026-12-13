//! WebAssembly binding (`docs/en/guide/api.md` §WASM): the same engine in a
//! browser or in Node, no server and no native module. Errors are thrown
//! as JS `Error`s named `BloomcastError` with `code` and `diagnostics`.

use bloomcast_core::normalize::Delimiters;
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine as CoreEngine, Options};
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EngineOptions {
    locale: Option<String>,
    strict: Option<bool>,
    strip_comments: Option<bool>,
    delimiters: Option<(String, String)>,
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[wasm_bindgen]
pub struct Engine {
    inner: CoreEngine,
}

#[wasm_bindgen]
impl Engine {
    /// `{ locale?, strict?, stripComments?, delimiters? }`, as in Node.
    #[wasm_bindgen(constructor)]
    pub fn new(options: JsValue) -> Result<Engine, JsValue> {
        let given: EngineOptions = if options.is_undefined() || options.is_null() {
            EngineOptions::default()
        } else {
            // Through `Value`: serde-wasm-bindgen reads only the fields a
            // struct declares, so a misspelt option would pass silently.
            serde_wasm_bindgen::from_value::<Value>(options)
                .map_err(|e| e.to_string())
                .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
                .map_err(|e| invalid_option(&format!("engine options: {e}")))?
        };
        let mut core = Options::default();
        if let Some(locale) = given.locale {
            core.locale = locale;
        }
        core.strict = given.strict.unwrap_or(core.strict);
        core.strip_comments = given.strip_comments.unwrap_or(core.strip_comments);
        if let Some((open, close)) = given.delimiters {
            core.delimiters = Delimiters::new(&open, &close).map_err(core_error)?;
        }
        Ok(Engine {
            inner: CoreEngine::new(core),
        })
    }

    /// Compiles a template (`Uint8Array`); throws on template errors.
    pub fn compile(&self, template: &[u8]) -> Result<Template, JsValue> {
        let compiled = self.inner.compile(template).map_err(core_error)?;
        Ok(Template {
            engine: self.inner.clone(),
            compiled,
        })
    }

    /// `{ ok, errors, warnings }` without throwing on template errors.
    pub fn lint(&self, template: &[u8]) -> Result<JsValue, JsValue> {
        let diagnostics = match self.inner.compile(template) {
            Ok(compiled) => compiled.diagnostics,
            Err(CoreError::Template(diagnostics)) => diagnostics,
            Err(other) => return Err(core_error(other)),
        };
        to_js(&report(&diagnostics))
    }
}

/// A compiled template, reusable.
#[wasm_bindgen]
pub struct Template {
    engine: CoreEngine,
    compiled: CompiledTemplate,
}

#[wasm_bindgen]
impl Template {
    /// The rendered DOCX as a `Uint8Array` (warnings are dropped).
    pub fn render(&self, data: JsValue) -> Result<Vec<u8>, JsValue> {
        Ok(self.rendered(data)?.0)
    }

    /// `{ docx, warnings }`.
    #[wasm_bindgen(js_name = renderWithReport)]
    pub fn render_with_report(&self, data: JsValue) -> Result<JsValue, JsValue> {
        let (docx, warnings) = self.rendered(data)?;
        let out = js_sys::Object::new();
        set(
            &out,
            "docx",
            &js_sys::Uint8Array::from(docx.as_slice()).into(),
        )?;
        set(&out, "warnings", &to_js(&json!(warnings))?)?;
        Ok(out.into())
    }

    /// Compile warnings and, with `data`, its problems against what the
    /// template expects (W101/W102 by JSON Pointer; E011 in strict mode).
    pub fn lint(&self, data: JsValue) -> Result<JsValue, JsValue> {
        let mut diagnostics = self.compiled.diagnostics.clone();
        if !data.is_undefined() {
            let data = checked(data)?;
            diagnostics.extend(self.engine.validate(&self.compiled, &data));
        }
        to_js(&report(&diagnostics))
    }

    /// The JSON Schema (draft 2020-12) of the data the template expects.
    pub fn schema(&self) -> Result<JsValue, JsValue> {
        to_js(&self.compiled.schema())
    }
}

impl Template {
    fn rendered(&self, data: JsValue) -> Result<(Vec<u8>, Vec<Diagnostic>), JsValue> {
        let data = checked(data)?;
        let rendered = self
            .engine
            .render(&self.compiled, &data)
            .map_err(core_error)?;
        Ok((rendered.document, rendered.diagnostics))
    }
}

/// `undefined`/`null` → `{}`; anything but a plain object is a TypeError.
fn checked(data: JsValue) -> Result<Value, JsValue> {
    if data.is_undefined() || data.is_null() {
        return Ok(json!({}));
    }
    let not_an_object = || -> JsValue { js_sys::TypeError::new("data must be an object").into() };
    if !data.is_object() || js_sys::Array::is_array(&data) {
        return Err(not_an_object());
    }
    match serde_wasm_bindgen::from_value::<Value>(data) {
        Ok(value @ Value::Object(_)) => Ok(value),
        Ok(_) => Err(not_an_object()),
        Err(e) => Err(js_sys::TypeError::new(&format!("data is not JSON: {e}")).into()),
    }
}

/// JSON → plain JS objects and arrays (not `Map`s).
fn to_js(value: &Value) -> Result<JsValue, JsValue> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| JsValue::from(js_sys::Error::new(&e.to_string())))
}

fn set(target: &js_sys::Object, key: &str, value: &JsValue) -> Result<(), JsValue> {
    js_sys::Reflect::set(target, &JsValue::from_str(key), value).map(|_| ())
}

fn report(diagnostics: &[Diagnostic]) -> Value {
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings})
}

fn invalid_option(message: &str) -> JsValue {
    core_error(CoreError::InvalidOption(message.to_string()))
}

/// An `Error` named `BloomcastError` with `code` and `diagnostics`.
fn core_error(error: CoreError) -> JsValue {
    let diagnostics = match &error {
        CoreError::Template(diagnostics) => json!(diagnostics),
        _ => json!([]),
    };
    let js = js_sys::Error::new(&format!("{} {error}", error.code()));
    js.set_name("BloomcastError");
    let object: &js_sys::Object = js.as_ref();
    // Setting properties on a fresh Error cannot fail; if it did, the
    // message still carries the code.
    let _ = set(object, "code", &JsValue::from_str(error.code()));
    if let Ok(list) = to_js(&diagnostics) {
        let _ = set(object, "diagnostics", &list);
    }
    js.into()
}
