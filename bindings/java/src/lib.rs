//! Java binding (`docs/en/guide/api.md` §Java): the native half of the
//! `io.github.duongbinh2k1.bloomcast` package, whose class `Native` declares
//! these functions.
//!
//! Engines and compiled templates live in a table here and Java holds their
//! ids, so no pointer crosses the boundary: a closed or unknown id is an
//! error, never a dangling pointer. Every entry point catches panics and
//! turns them into a Java exception, so a bug cannot take the JVM down.
//! Reports, warnings and schemas go to Java as JSON text, read there by a
//! small parser, which keeps the Java side free of dependencies.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use bloomcast_core::normalize::Delimiters;
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine as CoreEngine, Options};
use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject, JString, JThrowable, JValue};
use jni::sys::{jboolean, jbyteArray, jlong, jobjectArray, jstring};
use serde_json::{Value, json};

const EXCEPTION: &str = "io/github/duongbinh2k1/bloomcast/BloomcastException";

enum Handle {
    Engine(Arc<CoreEngine>),
    Template(Arc<CoreEngine>, Arc<CompiledTemplate>),
}

static HANDLES: LazyLock<RwLock<HashMap<jlong, Handle>>> = LazyLock::new(Default::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn store(handle: Handle) -> jlong {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    HANDLES
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, handle);
    id
}

fn engine(id: jlong) -> Result<Arc<CoreEngine>, Failure> {
    match HANDLES.read().unwrap_or_else(|e| e.into_inner()).get(&id) {
        Some(Handle::Engine(engine)) => Ok(Arc::clone(engine)),
        _ => Err(Failure::State("the engine is closed")),
    }
}

fn template(id: jlong) -> Result<(Arc<CoreEngine>, Arc<CompiledTemplate>), Failure> {
    match HANDLES.read().unwrap_or_else(|e| e.into_inner()).get(&id) {
        Some(Handle::Template(engine, compiled)) => Ok((Arc::clone(engine), Arc::clone(compiled))),
        _ => Err(Failure::State("the template is closed")),
    }
}

/// Why a call failed, mapped to the Java exception thrown for it.
enum Failure {
    /// `BloomcastException` with the code and diagnostics.
    Core(CoreError),
    /// `IllegalArgumentException`.
    Argument(String),
    /// `IllegalStateException`.
    State(&'static str),
    /// A JNI call failed; a Java exception is usually pending already.
    Jni(jni::errors::Error),
}

impl From<jni::errors::Error> for Failure {
    fn from(error: jni::errors::Error) -> Self {
        Self::Jni(error)
    }
}

impl From<CoreError> for Failure {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

/// Runs `body`, throwing its failure or panic as a Java exception and
/// returning `fallback` (ignored by the JVM once an exception is pending).
fn guard<'local, T>(
    env: &mut JNIEnv<'local>,
    fallback: T,
    body: impl FnOnce(&mut JNIEnv<'local>) -> Result<T, Failure>,
) -> T {
    let outcome = catch_unwind(AssertUnwindSafe(|| body(env)));
    let failure = match outcome {
        Ok(Ok(value)) => return value,
        Ok(Err(failure)) => failure,
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            throw(
                env,
                "java/lang/IllegalStateException",
                &format!("bloomcast panicked: {message}"),
            );
            return fallback;
        }
    };
    match failure {
        Failure::Core(error) => throw_core(env, &error),
        Failure::Argument(message) => throw(env, "java/lang/IllegalArgumentException", &message),
        Failure::State(message) => throw(env, "java/lang/IllegalStateException", message),
        Failure::Jni(error) => {
            if !env.exception_check().unwrap_or(true) {
                throw(
                    env,
                    "java/lang/IllegalStateException",
                    &format!("JNI: {error}"),
                );
            }
        }
    }
    fallback
}

fn throw(env: &mut JNIEnv<'_>, class: &str, message: &str) {
    if env.exception_check().unwrap_or(true) {
        return;
    }
    // Nothing more can be done if throwing itself fails.
    let _ = env.throw_new(class, message);
}

/// A `BloomcastException(message, code, diagnosticsJson)`.
fn throw_core(env: &mut JNIEnv<'_>, error: &CoreError) {
    let diagnostics = match error {
        CoreError::Template(diagnostics) => json!(diagnostics),
        _ => json!([]),
    };
    let built = (|| -> jni::errors::Result<JObject<'_>> {
        let message = env.new_string(format!("{} {error}", error.code()))?;
        let code = env.new_string(error.code())?;
        let diagnostics = env.new_string(diagnostics.to_string())?;
        env.new_object(
            EXCEPTION,
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&message),
                JValue::Object(&code),
                JValue::Object(&diagnostics),
            ],
        )
    })();
    match built {
        Ok(exception) => {
            let _ = env.throw(JThrowable::from(exception));
        }
        Err(_) => throw(env, "java/lang/IllegalStateException", &error.to_string()),
    }
}

fn bytes(env: &JNIEnv<'_>, array: &JByteArray<'_>, what: &str) -> Result<Vec<u8>, Failure> {
    if array.is_null() {
        return Err(Failure::Argument(format!("{what} must not be null")));
    }
    Ok(env.convert_byte_array(array)?)
}

fn optional_string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Result<Option<String>, Failure> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(value)?.into()))
}

/// UTF-8 JSON text of an object; `null` means `{}`.
fn data(env: &JNIEnv<'_>, array: &JByteArray<'_>) -> Result<Value, Failure> {
    if array.is_null() {
        return Ok(json!({}));
    }
    let text = env.convert_byte_array(array)?;
    match serde_json::from_slice::<Value>(&text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        Ok(_) => Err(Failure::Argument("data must be a JSON object".into())),
        Err(error) => Err(Failure::Argument(format!(
            "data is not valid JSON: {error}"
        ))),
    }
}

fn report(diagnostics: &[Diagnostic]) -> Value {
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings})
}

fn text(env: &mut JNIEnv<'_>, value: impl AsRef<str>) -> Result<jstring, Failure> {
    Ok(env.new_string(value)?.into_raw())
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_version<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        text(env, env!("CARGO_PKG_VERSION"))
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_engineNew<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    locale: JString<'local>,
    strict: jboolean,
    strip_comments: jboolean,
    open: JString<'local>,
    close: JString<'local>,
) -> jlong {
    guard(&mut env, 0, |env| {
        let mut options = Options::default();
        if let Some(locale) = optional_string(env, &locale)? {
            options.locale = locale;
        }
        options.strict = strict != 0;
        options.strip_comments = strip_comments != 0;
        let open = optional_string(env, &open)?;
        let close = optional_string(env, &close)?;
        if let (Some(open), Some(close)) = (open, close) {
            options.delimiters = Delimiters::new(&open, &close)?;
        }
        Ok(store(Handle::Engine(Arc::new(CoreEngine::new(options)))))
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_compile<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    engine_id: jlong,
    template: JByteArray<'local>,
) -> jlong {
    guard(&mut env, 0, |env| {
        let engine = engine(engine_id)?;
        let template = bytes(env, &template, "template")?;
        let compiled = engine.compile(&template)?;
        Ok(store(Handle::Template(engine, Arc::new(compiled))))
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_lintTemplate<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    engine_id: jlong,
    template: JByteArray<'local>,
) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let engine = engine(engine_id)?;
        let template = bytes(env, &template, "template")?;
        let diagnostics = match engine.compile(&template) {
            Ok(compiled) => compiled.diagnostics,
            Err(CoreError::Template(diagnostics)) => diagnostics,
            Err(other) => return Err(other.into()),
        };
        text(env, report(&diagnostics).to_string())
    })
}

/// Forgets an engine or template; unknown ids are ignored, so closing
/// twice is harmless. Templates keep their engine alive on their own.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_release<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    id: jlong,
) {
    guard(&mut env, (), |_| {
        let removed = HANDLES
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        // Dropped outside the lock: freeing a large template takes a while.
        drop(removed);
        Ok(())
    });
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_render<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let (engine, compiled) = template(template_id)?;
        let data = data(env, &data_json)?;
        let rendered = engine.render(&compiled, &data)?;
        Ok(env.byte_array_from_slice(&rendered.document)?.into_raw())
    })
}

/// `[document as byte[], warnings as JSON text]`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_renderWithReport<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> jobjectArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let (engine, compiled) = template(template_id)?;
        let data = data(env, &data_json)?;
        let rendered = engine.render(&compiled, &data)?;
        let document = env.byte_array_from_slice(&rendered.document)?;
        let warnings = env.new_string(json!(rendered.diagnostics).to_string())?;
        let pair = env.new_object_array(2, "java/lang/Object", JObject::null())?;
        env.set_object_array_element(&pair, 0, document)?;
        env.set_object_array_element(&pair, 1, warnings)?;
        Ok(pair.into_raw())
    })
}

/// Compile warnings and, when `data_json` is not null, the data's problems
/// against what the template expects.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_lintData<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let (engine, compiled) = template(template_id)?;
        let mut diagnostics = compiled.diagnostics.clone();
        if !data_json.is_null() {
            let data = data(env, &data_json)?;
            diagnostics.extend(engine.validate(&compiled, &data));
        }
        text(env, report(&diagnostics).to_string())
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_schema<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    template_id: jlong,
) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let (_, compiled) = template(template_id)?;
        text(env, compiled.schema().to_string())
    })
}

/// `"docx"`, `"xlsx"` or `"pptx"`: the format `render` returns.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_format<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    template_id: jlong,
) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let (_, compiled) = template(template_id)?;
        let format = if compiled.is_spreadsheet() {
            "xlsx"
        } else if compiled.is_presentation() {
            "pptx"
        } else {
            "docx"
        };
        text(env, format)
    })
}
