//! Route handlers. Rendering is CPU-bound and runs on the blocking pool.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use docgen_convert::{ConvertRequest, InputFormat};
use docgen_core::{CoreError, Diagnostic, Engine, Options, Rendered};
use serde_json::{Value, json};

use crate::request::{Job, RenderOptions};
use crate::{ApiError, AppState};

const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub(crate) async fn healthz(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({"status": "ok", "pdf": state.converters.names()}))
}

pub(crate) async fn render(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Response, ApiError> {
    tokio::time::timeout(state.config.timeout, render_job(&state, request))
        .await
        .map_err(|_| ApiError::timeout())?
}

async fn render_job(state: &AppState, request: Request) -> Result<Response, ApiError> {
    let job = Job::read(request).await?;
    // Check the engine first: a bad engine fails before any work.
    if job.output.pdf().is_some() {
        state
            .converters
            .pick(&job.options.engine)
            .map_err(|e| match e {
                docgen_convert::ConvertError::Unavailable(message)
                    if !state.converters.is_empty() =>
                {
                    ApiError::bad_request(message)
                }
                other => other.into(),
            })?;
    }
    let engine = Engine::new(options(&job.options));
    let (template, data) = (job.template, job.data);
    let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
    let rendered = tokio::task::spawn_blocking(move || -> Result<Rendered, CoreError> {
        let compiled = engine.compile(&template)?;
        let mut rendered = engine.render(&compiled, &data)?;
        let mut warnings = compiled.diagnostics;
        warnings.append(&mut rendered.diagnostics);
        rendered.diagnostics = warnings;
        Ok(rendered)
    })
    .await
    .map_err(ApiError::internal)??;
    let warnings = rendered.diagnostics;
    let mut fallback = None;
    let (body, content_type, file, engine_name) = match job.output.pdf() {
        Some(output) => {
            let request = ConvertRequest {
                input: InputFormat::Docx,
                output,
            };
            let converted = state
                .converters
                .convert(&job.options.engine, rendered.docx, request)
                .await?;
            fallback = converted.fallback;
            (
                converted.pdf,
                "application/pdf",
                "document.pdf",
                converted.backend,
            )
        }
        None => (rendered.docx, DOCX_TYPE, "document.docx", "docgen"),
    };
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disposition = format!("attachment; filename=\"{file}\"");
    headers.insert(header::CONTENT_DISPOSITION, header_value(&disposition));
    headers.insert("x-docgen-engine", HeaderValue::from_static(engine_name));
    if let Some(reason) = fallback {
        tracing::info!(engine = engine_name, %reason, "PDF engine fell back");
        let short: String = reason.chars().take(MAX_FALLBACK_HEADER).collect();
        headers.insert("x-docgen-fallback", header_value(&short));
    }
    headers.insert(
        "x-docgen-warnings",
        header_value(&warnings.len().to_string()),
    );
    if !warnings.is_empty() {
        let mut codes: Vec<&str> = warnings.iter().map(|d| d.code).collect();
        codes.dedup();
        headers.insert("x-docgen-warning-codes", header_value(&codes.join(",")));
    }
    Ok(response)
}

pub(crate) async fn lint(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Json<Value>, ApiError> {
    tokio::time::timeout(state.config.timeout, async {
        let job = Job::read(request).await?;
        let engine = Engine::new(options(&job.options));
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        let converters = state.converters.clone();
        // Data, when given, is checked against what the template expects;
        // PDF backends say what they cannot lay out (W201).
        let diagnostics =
            tokio::task::spawn_blocking(move || match engine.compile(&job.template) {
                Ok(compiled) => {
                    let mut diagnostics = compiled.diagnostics.clone();
                    if !job.data.is_null() {
                        diagnostics.extend(engine.validate(&compiled, &job.data));
                    }
                    diagnostics.extend(converters.gaps(&job.template).iter().map(gap));
                    Ok(diagnostics)
                }
                Err(CoreError::Template(diagnostics)) => Ok(diagnostics),
                Err(other) => Err(other),
            })
            .await
            .map_err(ApiError::internal)??;
        let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
            diagnostics.iter().partition(|d| d.is_error());
        Ok(Json(
            json!({"ok": errors.is_empty(), "errors": errors, "warnings": warnings}),
        ))
    })
    .await
    .map_err(|_| ApiError::timeout())?
}

/// The JSON Schema of the data a template expects; template errors fail
/// like a render does.
pub(crate) async fn schema(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Json<Value>, ApiError> {
    tokio::time::timeout(state.config.timeout, async {
        let job = Job::read(request).await?;
        let engine = Engine::new(options(&job.options));
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        let schema =
            tokio::task::spawn_blocking(move || engine.compile(&job.template).map(|c| c.schema()))
                .await
                .map_err(ApiError::internal)??;
        Ok(Json(schema))
    })
    .await
    .map_err(|_| ApiError::timeout())?
}

/// W201 for one feature a PDF backend cannot lay out.
fn gap(gap: &docgen_convert::Gap) -> Diagnostic {
    let then = match gap.next {
        Some(next) => format!("engine=auto converts the PDF with {next} instead"),
        None => format!(
            "engine={} fails, and no other PDF backend is configured",
            gap.backend
        ),
    };
    Diagnostic {
        code: "W201",
        message: format!(
            "the {} PDF backend cannot lay out {} ({}): {then}",
            gap.backend, gap.description, gap.feature
        ),
        location: docgen_core::Location {
            part: "word/document.xml".to_string(),
            paragraph: 0,
            table: None,
            snippet: String::new(),
        },
    }
}

fn options(request: &RenderOptions) -> Options {
    let defaults = Options::default();
    Options {
        strict: request.strict,
        locale: request.locale.clone().unwrap_or(defaults.locale.clone()),
        strip_comments: request.strip_comments.unwrap_or(defaults.strip_comments),
        ..defaults
    }
}

/// Header text we build ourselves is ASCII.
/// Longest `X-Docgen-Fallback` value, in characters.
const MAX_FALLBACK_HEADER: usize = 300;

fn header_value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}
