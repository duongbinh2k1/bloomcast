//! Java binding (`docs/en/guide/api.md` §Java): the native half of the
//! `io.github.duongbinh2k1.bloomcast` package, whose class `Native` declares
//! these functions.
//!
//! Engines and compiled templates live in a table here and Java holds their
//! ids, so no pointer crosses the boundary: a closed or unknown id is an
//! error, never a dangling pointer. Every entry point runs in `with_env`,
//! which catches panics, and resolves through `ThrowJava`, which turns
//! errors and panics into Java exceptions: a bug cannot take the JVM down.
//! Reports, warnings and schemas go to Java as JSON text, read there by a
//! small parser, which keeps the Java side free of dependencies.

use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use bloomcast_core::normalize::Delimiters;
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine as CoreEngine, Options};
use jni::errors::{Error as JniError, ErrorPolicy, JniError as JniCode};
use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JThrowable, JValue};
use jni::strings::{JNIStr, JNIString};
use jni::sys::{jboolean, jlong};
use jni::{Env, EnvUnowned, jni_sig, jni_str};
use serde_json::{Value, json};

const EXCEPTION: &JNIStr = jni_str!("io/github/duongbinh2k1/bloomcast/BloomcastException");
const ILLEGAL_ARGUMENT: &JNIStr = jni_str!("java/lang/IllegalArgumentException");
const ILLEGAL_STATE: &JNIStr = jni_str!("java/lang/IllegalStateException");
const OUT_OF_MEMORY: &JNIStr = jni_str!("java/lang/OutOfMemoryError");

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
    /// A JNI call failed.
    Jni(JniError),
}

impl From<JniError> for Failure {
    fn from(error: JniError) -> Self {
        Self::Jni(error)
    }
}

impl From<CoreError> for Failure {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

/// Throws a failure or panic as a Java exception. The value returned with
/// it is ignored by the JVM.
struct ThrowJava;

impl<T: Default> ErrorPolicy<T, Failure> for ThrowJava {
    type Captures<'local: 'method, 'method> = ();

    fn on_error<'local: 'method, 'method>(
        env: &mut Env<'local>,
        _: &mut Self::Captures<'local, 'method>,
        failure: Failure,
    ) -> jni::errors::Result<T> {
        match failure {
            Failure::Core(error) => throw_core(env, &error),
            Failure::Argument(message) => throw(env, ILLEGAL_ARGUMENT, &message),
            Failure::State(message) => throw(env, ILLEGAL_STATE, message),
            Failure::Jni(error @ JniError::JniCall(JniCode::NoMemory)) => {
                throw(env, OUT_OF_MEMORY, &format!("JNI: {error}"));
            }
            Failure::Jni(error) => throw(env, ILLEGAL_STATE, &format!("JNI: {error}")),
        }
        Ok(T::default())
    }

    fn on_panic<'local: 'method, 'method>(
        env: &mut Env<'local>,
        _: &mut Self::Captures<'local, 'method>,
        panic: Box<dyn Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        let message = panic
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown panic");
        throw(
            env,
            ILLEGAL_STATE,
            &format!("bloomcast panicked: {message}"),
        );
        Ok(T::default())
    }
}

/// Throws `class` unless an exception is pending already.
///
/// Classes are found with `find_class`, which asks the class loader of
/// `Native`. Passing the name to `throw_new` would ask the thread's context
/// class loader first, and where an application server holds two copies of
/// the library that can be the other copy's `BloomcastException`.
fn throw(env: &mut Env<'_>, class: &JNIStr, message: &str) {
    if env.exception_check() {
        return;
    }
    // `throw_new` returns an error for the exception it leaves pending, and
    // nothing more can be done if throwing itself fails.
    let _ = env
        .find_class(class)
        .and_then(|class| env.throw_new(class, JNIString::new(message)));
}

/// A `BloomcastException(message, code, diagnosticsJson)`.
fn throw_core(env: &mut Env<'_>, error: &CoreError) {
    match core_exception(env, error) {
        Ok(exception) => {
            // The error is the exception left pending, as in `throw`.
            let _ = env.throw(exception);
        }
        Err(_) => throw(env, ILLEGAL_STATE, &error.to_string()),
    }
}

fn core_exception<'local>(
    env: &mut Env<'local>,
    error: &CoreError,
) -> jni::errors::Result<JThrowable<'local>> {
    let diagnostics = match error {
        CoreError::Template(diagnostics) => json!(diagnostics),
        _ => json!([]),
    };
    let message = env.new_string(format!("{} {error}", error.code()))?;
    let code = env.new_string(error.code())?;
    let diagnostics = env.new_string(diagnostics.to_string())?;
    let class = env.find_class(EXCEPTION)?;
    let exception = env.new_object(
        class,
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
        &[
            JValue::Object(&message),
            JValue::Object(&code),
            JValue::Object(&diagnostics),
        ],
    )?;
    env.cast_local::<JThrowable>(exception)
}

fn bytes(env: &Env<'_>, array: &JByteArray<'_>, what: &str) -> Result<Vec<u8>, Failure> {
    if array.is_null() {
        return Err(Failure::Argument(format!("{what} must not be null")));
    }
    Ok(env.convert_byte_array(array)?)
}

fn optional_string(env: &Env<'_>, value: &JString<'_>) -> Result<Option<String>, Failure> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(value.try_to_string(env)?))
}

/// UTF-8 JSON text of an object; `null` means `{}`.
fn data(env: &Env<'_>, array: &JByteArray<'_>) -> Result<Value, Failure> {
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

fn text<'local>(env: &mut Env<'local>, value: impl AsRef<str>) -> Result<JString<'local>, Failure> {
    Ok(env.new_string(value)?)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_version<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    env.with_env(|env| text(env, env!("CARGO_PKG_VERSION")))
        .resolve::<ThrowJava>()
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_engineNew<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    locale: JString<'local>,
    strict: jboolean,
    strip_comments: jboolean,
    open: JString<'local>,
    close: JString<'local>,
) -> jlong {
    env.with_env(|env| {
        let mut options = Options::default();
        if let Some(locale) = optional_string(env, &locale)? {
            options.locale = locale;
        }
        options.strict = strict;
        options.strip_comments = strip_comments;
        let open = optional_string(env, &open)?;
        let close = optional_string(env, &close)?;
        if let (Some(open), Some(close)) = (open, close) {
            options.delimiters = Delimiters::new(&open, &close)?;
        }
        Ok(store(Handle::Engine(Arc::new(CoreEngine::new(options)))))
    })
    .resolve::<ThrowJava>()
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_compile<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    engine_id: jlong,
    template: JByteArray<'local>,
) -> jlong {
    env.with_env(|env| {
        let engine = engine(engine_id)?;
        let template = bytes(env, &template, "template")?;
        let compiled = engine.compile(&template)?;
        Ok(store(Handle::Template(engine, Arc::new(compiled))))
    })
    .resolve::<ThrowJava>()
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_lintTemplate<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    engine_id: jlong,
    template: JByteArray<'local>,
) -> JString<'local> {
    env.with_env(|env| {
        let engine = engine(engine_id)?;
        let template = bytes(env, &template, "template")?;
        let diagnostics = match engine.compile(&template) {
            Ok(compiled) => compiled.diagnostics,
            Err(CoreError::Template(diagnostics)) => diagnostics,
            Err(other) => return Err(other.into()),
        };
        text(env, report(&diagnostics).to_string())
    })
    .resolve::<ThrowJava>()
}

/// Forgets an engine or template; unknown ids are ignored, so closing
/// twice is harmless. Templates keep their engine alive on their own.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_release<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    id: jlong,
) {
    env.with_env(|_| {
        let removed = HANDLES
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        // Dropped outside the lock: freeing a large template takes a while.
        drop(removed);
        Ok(())
    })
    .resolve::<ThrowJava>();
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_render<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| {
        let (engine, compiled) = template(template_id)?;
        let data = data(env, &data_json)?;
        let rendered = engine.render(&compiled, &data)?;
        Ok(env.byte_array_from_slice(&rendered.document)?)
    })
    .resolve::<ThrowJava>()
}

/// `[document as byte[], warnings as JSON text]`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_renderWithReport<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> JObjectArray<'local> {
    env.with_env(|env| {
        let (engine, compiled) = template(template_id)?;
        let data = data(env, &data_json)?;
        let rendered = engine.render(&compiled, &data)?;
        let document = env.byte_array_from_slice(&rendered.document)?;
        let warnings = env.new_string(json!(rendered.diagnostics).to_string())?;
        let pair = JObjectArray::<JObject>::new(env, 2, JObject::null())?;
        pair.set_element(env, 0, document)?;
        pair.set_element(env, 1, warnings)?;
        Ok(pair)
    })
    .resolve::<ThrowJava>()
}

/// Compile warnings and, when `data_json` is not null, the data's problems
/// against what the template expects.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_lintData<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    template_id: jlong,
    data_json: JByteArray<'local>,
) -> JString<'local> {
    env.with_env(|env| {
        let (engine, compiled) = template(template_id)?;
        let mut diagnostics = compiled.diagnostics.clone();
        if !data_json.is_null() {
            let data = data(env, &data_json)?;
            diagnostics.extend(engine.validate(&compiled, &data));
        }
        text(env, report(&diagnostics).to_string())
    })
    .resolve::<ThrowJava>()
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_schema<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    template_id: jlong,
) -> JString<'local> {
    env.with_env(|env| {
        let (_, compiled) = template(template_id)?;
        text(env, compiled.schema().to_string())
    })
    .resolve::<ThrowJava>()
}

/// `"docx"`, `"xlsx"` or `"pptx"`: the format `render` returns.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_duongbinh2k1_bloomcast_Native_format<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    template_id: jlong,
) -> JString<'local> {
    env.with_env(|env| {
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
    .resolve::<ThrowJava>()
}
