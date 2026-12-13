//! Python binding (`docs/en/guide/api.md` §Python). The package `bloomcast`
//! (`python/bloomcast/__init__.py`) re-exports this module, `bloomcast._native`.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bloomcast_core::normalize::Delimiters;
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine as CoreEngine, Options};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyBool, PyByteArray, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple,
};
use serde_json::{Map, Number, Value, json};

create_exception!(
    _native,
    BloomcastError,
    PyException,
    "Template errors, data errors in strict mode, bad files and options. \
     `code` is the first error code (e.g. \"E001\"), `diagnostics` the errors then warnings."
);

/// Nesting beyond this is refused: deeper data is either a mistake or a
/// cycle (a list containing itself).
const MAX_DEPTH: usize = 128;

#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pyclass(frozen, module = "bloomcast")]
struct Engine {
    inner: Arc<CoreEngine>,
}

#[pymethods]
impl Engine {
    #[new]
    #[pyo3(signature = (*, locale = None, strict = false, strip_comments = true, delimiters = None))]
    fn new(
        locale: Option<String>,
        strict: bool,
        strip_comments: bool,
        delimiters: Option<(String, String)>,
    ) -> PyResult<Self> {
        let mut options = Options::default();
        if let Some(locale) = locale {
            options.locale = locale;
        }
        options.strict = strict;
        options.strip_comments = strip_comments;
        if let Some((open, close)) = delimiters {
            options.delimiters = Delimiters::new(&open, &close).map_err(core_error)?;
        }
        Ok(Self {
            inner: Arc::new(CoreEngine::new(options)),
        })
    }

    /// Compiles a template; raises `BloomcastError` on template errors.
    fn compile(&self, py: Python<'_>, template: &[u8]) -> PyResult<Template> {
        let compiled = py
            .detach(|| self.inner.compile(template))
            .map_err(core_error)?;
        Ok(Template {
            engine: Arc::clone(&self.inner),
            compiled: Arc::new(compiled),
        })
    }

    /// `{"ok", "errors", "warnings"}` of a template, without raising on
    /// template errors.
    fn lint<'py>(&self, py: Python<'py>, template: &[u8]) -> PyResult<Bound<'py, PyAny>> {
        let diagnostics = match py.detach(|| self.inner.compile(template)) {
            Ok(compiled) => compiled.diagnostics,
            Err(CoreError::Template(diagnostics)) => diagnostics,
            Err(other) => return Err(core_error(other)),
        };
        to_python(py, &report(&diagnostics))
    }
}

/// A compiled template, reusable and safe to render from several threads.
#[pyclass(frozen, module = "bloomcast")]
struct Template {
    engine: Arc<CoreEngine>,
    compiled: Arc<CompiledTemplate>,
}

#[pymethods]
impl Template {
    /// The rendered DOCX; warnings are dropped (see `render_with_report`).
    #[pyo3(signature = (data = None))]
    fn render<'py>(
        &self,
        py: Python<'py>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let (docx, _) = self.rendered(py, data)?;
        Ok(PyBytes::new(py, &docx))
    }

    /// `(docx, warnings)`.
    #[pyo3(signature = (data = None))]
    fn render_with_report<'py>(
        &self,
        py: Python<'py>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyAny>)> {
        let (docx, warnings) = self.rendered(py, data)?;
        let warnings = to_python(py, &json!(warnings))?;
        Ok((PyBytes::new(py, &docx), warnings))
    }

    /// Compile warnings and, when `data` is given, its problems against
    /// what the template expects (W101/W102 by JSON Pointer; E011 in
    /// strict mode).
    #[pyo3(signature = (data = None))]
    fn lint<'py>(
        &self,
        py: Python<'py>,
        data: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let mut diagnostics = self.compiled.diagnostics.clone();
        if let Some(data) = data {
            let data = checked(data)?;
            diagnostics.extend(self.engine.validate(&self.compiled, &data));
        }
        to_python(py, &report(&diagnostics))
    }

    /// The JSON Schema (draft 2020-12) of the data the template expects.
    fn schema<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_python(py, &self.compiled.schema())
    }
}

impl Template {
    fn rendered(
        &self,
        py: Python<'_>,
        data: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<(Vec<u8>, Vec<Diagnostic>)> {
        let data = match data {
            Some(data) => checked(data)?,
            None => json!({}),
        };
        let rendered = py
            .detach(|| self.engine.render(&self.compiled, &data))
            .map_err(core_error)?;
        Ok((rendered.document, rendered.diagnostics))
    }
}

/// `None` → `{}`; anything but a mapping is a TypeError.
fn checked(data: &Bound<'_, PyAny>) -> PyResult<Value> {
    if data.is_none() {
        return Ok(json!({}));
    }
    if !data.is_instance_of::<PyDict>() {
        return Err(PyTypeError::new_err("data must be a dict"));
    }
    to_json(data, 0)
}

/// Python data → JSON. Beyond JSON's types: `bytes` become base64 (image
/// data), `Decimal` its exact text (read by `number`/`money`), `date` and
/// `datetime` their ISO text (read by `date`), tuples lists.
fn to_json(value: &Bound<'_, PyAny>, depth: usize) -> PyResult<Value> {
    if depth > MAX_DEPTH {
        return Err(PyValueError::new_err(format!(
            "data is nested more than {MAX_DEPTH} levels deep (or contains itself)"
        )));
    }
    if value.is_none() {
        return Ok(Value::Null);
    }
    // `bool` before `int`: in Python, `True` is an int.
    if let Ok(b) = value.cast::<PyBool>() {
        return Ok(Value::Bool(b.is_true()));
    }
    if value.is_instance_of::<PyInt>() {
        if let Ok(n) = value.extract::<i64>() {
            return Ok(Value::from(n));
        }
        if let Ok(n) = value.extract::<u64>() {
            return Ok(Value::from(n));
        }
        // Too big for 64 bits: its digits, which `number`/`money` read exactly.
        return Ok(Value::String(value.str()?.to_string()));
    }
    if let Ok(f) = value.cast::<PyFloat>() {
        return Number::from_f64(f.value())
            .map(Value::Number)
            .ok_or_else(|| PyValueError::new_err("data holds NaN or infinity"));
    }
    if let Ok(s) = value.cast::<PyString>() {
        return Ok(Value::String(s.to_cow()?.into_owned()));
    }
    if let Ok(b) = value.cast::<PyBytes>() {
        return Ok(Value::String(BASE64.encode(b.as_bytes())));
    }
    if let Ok(b) = value.cast::<PyByteArray>() {
        return Ok(Value::String(BASE64.encode(b.to_vec())));
    }
    if let Ok(dict) = value.cast::<PyDict>() {
        let mut map = Map::new();
        for (key, item) in dict.iter() {
            let key = key.cast::<PyString>().map_err(|_| {
                PyTypeError::new_err(format!(
                    "data keys must be strings, found {}",
                    type_name(&key)
                ))
            })?;
            map.insert(key.to_cow()?.into_owned(), to_json(&item, depth + 1)?);
        }
        return Ok(Value::Object(map));
    }
    if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
        let items = value
            .try_iter()?
            .map(|item| to_json(&item?, depth + 1))
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(Value::Array(items));
    }
    match type_name(value).as_str() {
        "Decimal" => Ok(Value::String(value.str()?.to_string())),
        "date" | "datetime" => Ok(Value::String(
            value.call_method0("isoformat")?.str()?.to_string(),
        )),
        other => Err(PyTypeError::new_err(format!(
            "data cannot hold a value of type {other}"
        ))),
    }
}

fn type_name(value: &Bound<'_, PyAny>) -> String {
    value
        .get_type()
        .name()
        .map_or_else(|_| "?".to_string(), |n| n.to_string())
}

/// JSON → Python through the standard `json` module: dicts, lists, str,
/// int, float, bool and None.
fn to_python<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    py.import("json")?
        .call_method1("loads", (value.to_string(),))
}

fn report(diagnostics: &[Diagnostic]) -> Value {
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings})
}

/// A `BloomcastError` carrying the code and diagnostics.
fn core_error(error: CoreError) -> PyErr {
    let message = format!("{} {error}", error.code());
    let code = error.code();
    let diagnostics = match &error {
        CoreError::Template(diagnostics) => json!(diagnostics),
        _ => json!([]),
    };
    Python::attach(|py| {
        let err = BloomcastError::new_err(message);
        let instance = err.value(py);
        let filled = (|| -> PyResult<()> {
            instance.setattr("code", code)?;
            instance.setattr("diagnostics", to_python(py, &diagnostics)?)?;
            Ok(())
        })();
        match filled {
            Ok(()) => err,
            Err(other) => other,
        }
    })
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(version, module)?)?;
    module.add_class::<Engine>()?;
    module.add_class::<Template>()?;
    module.add("BloomcastError", module.py().get_type::<BloomcastError>())?;
    Ok(())
}
