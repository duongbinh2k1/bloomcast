//! Route handlers. Rendering is CPU-bound and runs on the blocking pool.

use std::sync::{Arc, Mutex, OnceLock};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use bloomcast_convert::{ConvertRequest, InputFormat};
use bloomcast_core::{CompiledTemplate, CoreError, Diagnostic, Engine, Options, Rendered};
use serde_json::{Value, json};

use crate::cache::Key;
use crate::request::{Job, Output, RenderOptions, Source};
use crate::store::sha256_hex;
use crate::{ApiError, AppState};

pub(crate) const DOCX_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
pub(crate) const XLSX_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub(crate) const PPTX_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation";

pub(crate) async fn healthz(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({"status": "ok", "pdf": state.converters.names()}))
}

pub(crate) async fn stats(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(state.stats.to_json())
}

pub(crate) async fn render(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        render_job(&work, request).await
    })
    .await
}

/// Runs a request's work as its own task, answering 504 past the timeout.
/// The work cannot be stopped midway (rendering and layout run on blocking
/// threads): it keeps its render permit until it ends, so a request that
/// timed out still counts against `max_concurrent_renders`.
pub(crate) async fn deadline<T: Send + 'static>(
    timeout: std::time::Duration,
    work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    let task = tokio::spawn(work);
    match tokio::time::timeout(timeout, task).await {
        Ok(joined) => joined.map_err(ApiError::internal)?,
        Err(_) => Err(ApiError::timeout()),
    }
}

/// A template: its SHA-256 at once, its bytes when needed. A stored
/// template's file is read only when the compiled-template cache misses.
pub(crate) struct Loaded {
    pub sha256: String,
    /// `(id, version)` of a stored template.
    pub stored: Option<(String, u64)>,
    bytes: OnceLock<Arc<[u8]>>,
}

impl Loaded {
    pub(crate) fn inline(bytes: Arc<[u8]>, sha256: String) -> Self {
        Self {
            sha256,
            stored: None,
            bytes: OnceLock::from(bytes),
        }
    }

    /// The template's bytes, read from the store the first time.
    pub(crate) async fn bytes(&self, state: &Arc<AppState>) -> Result<Arc<[u8]>, ApiError> {
        if let Some(bytes) = self.bytes.get() {
            return Ok(Arc::clone(bytes));
        }
        let Some((id, version)) = self.stored.clone() else {
            return Err(ApiError::internal("an inline template without bytes"));
        };
        let (state, sha256) = (Arc::clone(state), self.sha256.clone());
        let bytes: Arc<[u8]> = tokio::task::spawn_blocking(move || {
            let store = state.store()?;
            let info = store.info(&id, Some(version))?;
            if info.sha256 != sha256 {
                return Err(ApiError::internal(format!(
                    "{id}@{version} changed on disk"
                )));
            }
            store.file(&id, &info)
        })
        .await
        .map_err(ApiError::internal)??
        .into();
        Ok(Arc::clone(self.bytes.get_or_init(|| bytes)))
    }
}

/// A template from the request: inline bytes are hashed, a stored one is
/// resolved to its version and SHA-256 from its metadata alone.
pub(crate) async fn load(state: &Arc<AppState>, source: Source) -> Result<Loaded, ApiError> {
    match source {
        Source::Inline(bytes) => {
            let bytes: Arc<[u8]> = bytes.into();
            let hashed = Arc::clone(&bytes);
            let sha256 = tokio::task::spawn_blocking(move || sha256_hex(&hashed))
                .await
                .map_err(ApiError::internal)?;
            Ok(Loaded::inline(bytes, sha256))
        }
        Source::Stored { id, version } => {
            let state = Arc::clone(state);
            tokio::task::spawn_blocking(move || {
                let info = state.store()?.info(&id, version)?;
                Ok(Loaded {
                    sha256: info.sha256,
                    stored: Some((id, info.version)),
                    bytes: OnceLock::new(),
                })
            })
            .await
            .map_err(ApiError::internal)?
        }
    }
}

/// Compiles on the blocking pool, or takes the compiled template from the
/// cache. Sub-templates (`{{> name}}`) are the latest versions of stored
/// templates; a cached template is compiled again once one of them has
/// changed. Call it holding a render permit.
pub(crate) async fn compile(
    state: &Arc<AppState>,
    engine: &Engine,
    loaded: &Loaded,
) -> Result<Arc<CompiledTemplate>, ApiError> {
    let key = Key {
        sha256: loaded.sha256.clone(),
        locale: engine.options().locale.clone(),
        strip_comments: engine.options().strip_comments,
    };
    let hit = state.cache.lock().map_err(ApiError::internal)?.get(&key);
    if let Some((compiled, used)) = hit {
        let checked = Arc::clone(state);
        let fresh = tokio::task::spawn_blocking(move || current(&checked, &used))
            .await
            .map_err(ApiError::internal)?;
        if fresh {
            return Ok(compiled);
        }
    }
    let bytes = loaded.bytes(state).await?;
    let (engine, state) = (engine.clone(), Arc::clone(state));
    tokio::task::spawn_blocking(move || {
        let used: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let engine = match state.store() {
            Ok(_) => {
                let (state, used) = (Arc::clone(&state), Arc::clone(&used));
                Engine::new(engine.options().clone().with_partials(move |name: &str| {
                    let (info, bytes) = state.store().ok()?.read(name, None).ok()?;
                    if let Ok(mut used) = used.lock() {
                        used.push((name.to_string(), info.sha256));
                    }
                    Some(bytes)
                }))
            }
            Err(_) => engine,
        };
        let compiled = Arc::new(engine.compile(&bytes)?);
        let used = std::mem::take(&mut *used.lock().map_err(ApiError::internal)?);
        state
            .cache
            .lock()
            .map_err(ApiError::internal)?
            .insert(key, Arc::clone(&compiled), used);
        Ok(compiled)
    })
    .await
    .map_err(ApiError::internal)?
}

/// Whether every sub-template a cached template was compiled with is still
/// the latest version of its stored template.
fn current(state: &AppState, used: &[(String, String)]) -> bool {
    used.iter().all(|(name, sha256)| {
        state
            .store()
            .ok()
            .and_then(|store| store.info(name, None).ok())
            .is_some_and(|latest| latest.sha256 == *sha256)
    })
}

/// Fails at once when `engine` cannot make the PDF `output` asks for.
pub(crate) fn check_engine(state: &AppState, output: Output, engine: &str) -> Result<(), ApiError> {
    if output.pdf().is_none() {
        return Ok(());
    }
    state
        .converters
        .pick(engine)
        .map(|_| ())
        .map_err(|e| match e {
            bloomcast_convert::ConvertError::Unavailable(message)
                if !state.converters.is_empty() =>
            {
                ApiError::bad_request(message)
            }
            other => other.into(),
        })
}

/// A rendered (and maybe converted) document.
pub(crate) struct Produced {
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub extension: &'static str,
    /// The PDF backend, or `bloomcast` for DOCX.
    pub engine: &'static str,
    /// Why `engine=auto` moved past its first backend.
    pub fallback: Option<String>,
    /// The template's warnings, then the render's.
    pub warnings: Vec<Diagnostic>,
}

/// Renders `data` and converts it when `output` is a PDF. Call it holding
/// a render permit.
pub(crate) async fn produce(
    state: &AppState,
    engine: &Engine,
    compiled: &Arc<CompiledTemplate>,
    data: Value,
    output: Output,
    engine_choice: &str,
) -> Result<Produced, ApiError> {
    let (spreadsheet, presentation) = (compiled.is_spreadsheet(), compiled.is_presentation());
    let (engine, compiled) = (engine.clone(), Arc::clone(compiled));
    let rendered = tokio::task::spawn_blocking(move || -> Result<Rendered, CoreError> {
        let mut rendered = engine.render(&compiled, &data)?;
        let mut warnings = compiled.diagnostics.clone();
        warnings.append(&mut rendered.diagnostics);
        rendered.diagnostics = warnings;
        Ok(rendered)
    })
    .await
    .map_err(ApiError::internal)??;
    let warnings = rendered.diagnostics;
    let (input, content_type) = if spreadsheet {
        (InputFormat::Xlsx, XLSX_TYPE)
    } else if presentation {
        (InputFormat::Pptx, PPTX_TYPE)
    } else {
        (InputFormat::Docx, DOCX_TYPE)
    };
    let Some(pdf) = output.pdf() else {
        return Ok(Produced {
            body: rendered.document,
            content_type,
            extension: input.extension(),
            engine: "bloomcast",
            fallback: None,
            warnings,
        });
    };
    let request = ConvertRequest { input, output: pdf };
    let converted = state
        .converters
        .convert(engine_choice, rendered.document, request)
        .await
        .inspect_err(|_| state.stats.failed())?;
    state.stats.converted(converted.backend, &converted.skipped);
    for skip in &converted.skipped {
        tracing::info!(
            from = skip.backend,
            to = converted.backend,
            features = %skip.features.join(","),
            "PDF engine fell back"
        );
    }
    Ok(Produced {
        body: converted.pdf,
        content_type: "application/pdf",
        extension: "pdf",
        engine: converted.backend,
        fallback: converted.fallback,
        warnings,
    })
}

async fn render_job(state: &Arc<AppState>, request: Request) -> Result<Response, ApiError> {
    let job = Job::read(request).await?;
    // Check the engine first: a bad engine fails before any work.
    check_engine(state, job.output, &job.options.engine)?;
    let engine = Engine::new(options(&job.options));
    let loaded = load(state, job.template).await?;
    let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
    let compiled = compile(state, &engine, &loaded).await?;
    let produced = produce(
        state,
        &engine,
        &compiled,
        job.data,
        job.output,
        &job.options.engine,
    )
    .await?;
    let (body, content_type, engine_name, fallback, warnings) = (
        produced.body,
        produced.content_type,
        produced.engine,
        produced.fallback,
        produced.warnings,
    );
    let file = format!("document.{}", produced.extension);
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disposition = format!("attachment; filename=\"{file}\"");
    headers.insert(header::CONTENT_DISPOSITION, header_value(&disposition));
    headers.insert("x-bloomcast-engine", HeaderValue::from_static(engine_name));
    if let Some((id, version)) = &loaded.stored {
        headers.insert(
            "x-bloomcast-template",
            header_value(&format!("{id}@{version}")),
        );
    }
    if let Some(reason) = fallback {
        let short: String = reason.chars().take(MAX_FALLBACK_HEADER).collect();
        headers.insert("x-bloomcast-fallback", header_value(&short));
    }
    headers.insert(
        "x-bloomcast-warnings",
        header_value(&warnings.len().to_string()),
    );
    if !warnings.is_empty() {
        let mut codes: Vec<&str> = warnings.iter().map(|d| d.code).collect();
        codes.dedup();
        headers.insert("x-bloomcast-warning-codes", header_value(&codes.join(",")));
    }
    Ok(response)
}

pub(crate) async fn lint(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Json<Value>, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        let state = work;
        let job = Job::read(request).await?;
        let engine = Engine::new(options(&job.options));
        let loaded = load(&state, job.template).await?;
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        Ok(Json(lint_report(&state, &engine, &loaded, job.data).await?))
    })
    .await
}

/// `{"ok", "errors", "warnings"}`: template errors and warnings, the
/// problems of `data` (unless null) against what the template expects, and
/// W201 for what a PDF backend cannot lay out. Template errors are part of
/// the report, not an error answer. Call it holding a render permit.
pub(crate) async fn lint_report(
    state: &Arc<AppState>,
    engine: &Engine,
    loaded: &Loaded,
    data: Value,
) -> Result<Value, ApiError> {
    let compiled = match compile(state, engine, loaded).await {
        Ok(compiled) => compiled,
        Err(error) => match error.template_diagnostics() {
            Some(diagnostics) => return Ok(report(diagnostics)),
            None => return Err(error),
        },
    };
    let (engine, converters) = (engine.clone(), state.converters.clone());
    let diagnostics = tokio::task::spawn_blocking(move || {
        let mut diagnostics = compiled.diagnostics.clone();
        if !data.is_null() {
            diagnostics.extend(engine.validate(&compiled, &data));
        }
        // A gap belongs to the whole package: point at its main part.
        let part = if compiled.is_spreadsheet() {
            "xl/workbook.xml"
        } else if compiled.is_presentation() {
            "ppt/presentation.xml"
        } else {
            "word/document.xml"
        };
        // The compiled template holds the package as given.
        let gaps = converters.gaps(&compiled.template);
        diagnostics.extend(gaps.iter().map(|g| gap(g, part)));
        diagnostics
    })
    .await
    .map_err(ApiError::internal)?;
    Ok(report(&diagnostics))
}

pub(crate) fn report(diagnostics: &[Diagnostic]) -> Value {
    let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
        diagnostics.iter().partition(|d| d.is_error());
    json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings})
}

/// The JSON Schema of the data a template expects; template errors fail
/// like a render does.
pub(crate) async fn schema(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Json<Value>, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        let state = work;
        let job = Job::read(request).await?;
        let engine = Engine::new(options(&job.options));
        let loaded = load(&state, job.template).await?;
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        Ok(Json(compile(&state, &engine, &loaded).await?.schema()))
    })
    .await
}

/// W201 for one feature a PDF backend cannot lay out.
fn gap(gap: &bloomcast_convert::Gap, part: &str) -> Diagnostic {
    let then = match gap.next {
        Some(next) => format!("engine=auto converts the PDF with {next} instead"),
        None => format!(
            "engine={} fails, and no other PDF backend is configured",
            gap.backend
        ),
    };
    Diagnostic {
        code: "W201",
        message: match &gap.detail {
            Some(detail) => format!(
                "the {} PDF backend cannot lay out {} ({}: {detail}): {then}",
                gap.backend, gap.description, gap.feature
            ),
            None => format!(
                "the {} PDF backend cannot lay out {} ({}): {then}",
                gap.backend, gap.description, gap.feature
            ),
        },
        location: bloomcast_core::Location {
            part: part.to_string(),
            paragraph: 0,
            table: None,
            snippet: String::new(),
        },
    }
}

pub(crate) fn options(request: &RenderOptions) -> Options {
    let defaults = Options::default();
    Options {
        strict: request.strict,
        locale: request.locale.clone().unwrap_or(defaults.locale.clone()),
        strip_comments: request.strip_comments.unwrap_or(defaults.strip_comments),
        ..defaults
    }
}

/// Header text we build ourselves is ASCII.
/// Longest `X-Bloomcast-Fallback` value, in characters.
const MAX_FALLBACK_HEADER: usize = 300;

fn header_value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::Semaphore;

    use super::*;

    #[tokio::test]
    async fn work_past_the_deadline_keeps_its_permit_until_it_ends() {
        let renders = Arc::new(Semaphore::new(1));
        let held = Arc::clone(&renders);
        let answer = deadline(Duration::from_millis(20), async move {
            let _permit = held.acquire().await.map_err(ApiError::internal)?;
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(())
        })
        .await;
        assert!(answer.is_err());
        // Answered, but the work still runs and counts as a render.
        assert_eq!(renders.available_permits(), 0);
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(renders.available_permits(), 1);
    }
}
