//! Node.js binding (`docs/en/guide/api.md` §Node). `index.js` wraps it: errors
//! thrown here carry a JSON payload that becomes a `BloomcastError`.

use std::sync::Arc;

use bloomcast_core::normalize::Delimiters;
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine as CoreEngine, Options};
use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Error, Status, Task};
use napi_derive::napi;
use serde_json::{Value, json};

/// Marks a structured bloomcast error inside a JS `Error` message.
const ERROR_MARKER: &str = "BLOOMCAST_ERROR:";

#[napi(object)]
pub struct EngineOptions {
    /// `vi-VN` (default) or `en-US`.
    pub locale: Option<String>,
    /// Missing or wrong data throws (E011) instead of warning.
    pub strict: Option<bool>,
    /// Remove the template's comments from the output (default true).
    pub strip_comments: Option<bool>,
    /// Tag delimiters, default `["{{", "}}"]`.
    pub delimiters: Option<Vec<String>>,
}

#[napi]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[napi]
pub struct Engine {
    inner: Arc<CoreEngine>,
}

#[napi]
impl Engine {
    #[napi(constructor)]
    pub fn new(options: Option<EngineOptions>) -> napi::Result<Self> {
        let mut core = Options::default();
        if let Some(options) = options {
            if let Some(locale) = options.locale {
                core.locale = locale;
            }
            core.strict = options.strict.unwrap_or(core.strict);
            core.strip_comments = options.strip_comments.unwrap_or(core.strip_comments);
            if let Some(pair) = options.delimiters {
                let [open, close] = pair.as_slice() else {
                    return Err(core_error(CoreError::InvalidOption(
                        "delimiters must be [open, close]".to_string(),
                    )));
                };
                core.delimiters = Delimiters::new(open, close).map_err(core_error)?;
            }
        }
        Ok(Self {
            inner: Arc::new(CoreEngine::new(core)),
        })
    }

    /// Compiles a template; throws on template errors.
    #[napi]
    pub fn compile(&self, template: Buffer) -> napi::Result<Template> {
        let compiled = self.inner.compile(&template).map_err(core_error)?;
        Ok(Template {
            engine: Arc::clone(&self.inner),
            compiled: Arc::new(compiled),
        })
    }

    /// Errors and warnings of a template, without throwing on template errors.
    #[napi]
    pub fn lint(&self, template: Buffer) -> napi::Result<Value> {
        let diagnostics = match self.inner.compile(&template) {
            Ok(compiled) => compiled.diagnostics,
            Err(CoreError::Template(diagnostics)) => diagnostics,
            Err(other) => return Err(core_error(other)),
        };
        Ok(report(&diagnostics))
    }
}

/// A compiled template, reusable and safe to render concurrently.
#[napi]
pub struct Template {
    engine: Arc<CoreEngine>,
    compiled: Arc<CompiledTemplate>,
}

#[napi]
impl Template {
    /// The DOCX; warnings are dropped (see `renderWithReport`).
    #[napi]
    pub fn render(&self, data: Option<Value>) -> napi::Result<Buffer> {
        let (docx, _) = render(&self.engine, &self.compiled, data)?;
        Ok(docx.into())
    }

    /// `{ docx, warnings }`.
    #[napi]
    pub fn render_with_report(&self, data: Option<Value>) -> napi::Result<RenderReport> {
        let (docx, warnings) = render(&self.engine, &self.compiled, data)?;
        Ok(RenderReport {
            docx: docx.into(),
            warnings: warnings.iter().map(to_json).collect(),
        })
    }

    /// Renders on the libuv thread pool; resolves to the DOCX.
    #[napi(ts_return_type = "Promise<Buffer>")]
    pub fn render_async(&self, data: Option<Value>) -> napi::Result<AsyncTask<RenderTask>> {
        let data = checked(data)?;
        Ok(AsyncTask::new(RenderTask {
            engine: Arc::clone(&self.engine),
            compiled: Arc::clone(&self.compiled),
            data,
        }))
    }

    /// Compile warnings (a compiled template has no errors), and, when
    /// `data` is given, its problems against what the template expects.
    #[napi]
    pub fn lint(&self, data: Option<Value>) -> napi::Result<Value> {
        let mut diagnostics = self.compiled.diagnostics.clone();
        if data.is_some() {
            let data = checked(data)?;
            diagnostics.extend(self.engine.validate(&self.compiled, &data));
        }
        Ok(report(&diagnostics))
    }

    /// The JSON Schema of the data the template expects.
    #[napi]
    pub fn schema(&self) -> Value {
        self.compiled.schema()
    }
}

#[napi(object)]
pub struct RenderReport {
    pub docx: Buffer,
    pub warnings: Vec<Value>,
}

pub struct RenderTask {
    engine: Arc<CoreEngine>,
    compiled: Arc<CompiledTemplate>,
    data: Value,
}

impl Task for RenderTask {
    type Output = Vec<u8>;
    type JsValue = Buffer;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        self.engine
            .render(&self.compiled, &self.data)
            .map(|rendered| rendered.document)
            .map_err(core_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output.into())
    }
}

/// `undefined`/`null` → `{}`; anything but an object is a TypeError.
fn checked(data: Option<Value>) -> napi::Result<Value> {
    match data {
        None | Some(Value::Null) => Ok(json!({})),
        Some(value @ Value::Object(_)) => Ok(value),
        Some(_) => Err(Error::new(
            Status::InvalidArg,
            "data must be an object".to_string(),
        )),
    }
}

fn render(
    engine: &CoreEngine,
    compiled: &CompiledTemplate,
    data: Option<Value>,
) -> napi::Result<(Vec<u8>, Vec<Diagnostic>)> {
    let data = checked(data)?;
    let rendered = engine.render(compiled, &data).map_err(core_error)?;
    Ok((rendered.document, rendered.diagnostics))
}

fn to_json(diagnostic: &Diagnostic) -> Value {
    serde_json::to_value(diagnostic).unwrap_or(Value::Null)
}

fn report(diagnostics: &[Diagnostic]) -> Value {
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings})
}

/// A JS `Error` whose message carries the code, message and diagnostics.
fn core_error(error: CoreError) -> Error {
    let diagnostics = match &error {
        CoreError::Template(diagnostics) => diagnostics.iter().map(to_json).collect(),
        _ => Vec::new(),
    };
    let payload = json!({
        "code": error.code(),
        "message": format!("{} {error}", error.code()),
        "diagnostics": diagnostics,
    });
    Error::new(Status::GenericFailure, format!("{ERROR_MARKER}{payload}"))
}
