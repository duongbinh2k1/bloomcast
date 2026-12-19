//! Batch jobs (`docs/en/guide/api.md` §Batch, ADR 0006): one template rendered
//! with many data items in the background; results are fetched per item or
//! as a ZIP, and a webhook can announce the end.

mod store;
mod webhook;

use std::io::{Cursor, Write};
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use bloomcast_core::{CompiledTemplate, Engine};
use serde::Deserialize;
use serde_json::Value;

pub(crate) use store::Jobs;
use store::{Item, Job, Made};
pub(crate) use webhook::TIMEOUT as WEBHOOK_TIMEOUT;

use crate::handlers::{check_engine, compile, deadline, load, options, produce};
use crate::request::{Output, RenderOptions, TemplateRef};
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct JobRequest {
    template: Option<TemplateRef>,
    items: Vec<Value>,
    #[serde(default)]
    output: Output,
    #[serde(default)]
    options: RenderOptions,
    webhook: Option<String>,
}

/// `POST /v1/jobs`: checks the request and compiles the template before
/// answering `202`, so only data and conversion can fail later.
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let work = Arc::clone(&state);
    deadline(
        state.config.timeout,
        async move { accept(&work, request).await },
    )
    .await
}

async fn accept(state: &Arc<AppState>, request: Request) -> Result<Response, ApiError> {
    let is_json = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("application/json"));
    if !is_json {
        return Err(ApiError::bad_request("send a job as application/json"));
    }
    let body = Bytes::from_request(request, &())
        .await
        .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
    let job: JobRequest = serde_json::from_slice(&body)
        .map_err(|e| ApiError::bad_request(format!("invalid job: {e}")))?;
    let max = state.config.max_job_items;
    if job.items.is_empty() || job.items.len() > max {
        return Err(ApiError::bad_request(format!(
            "\"items\" must hold 1 to {max} data objects, found {}",
            job.items.len()
        )));
    }
    check_engine(state, job.output, &job.options.engine)?;
    let webhook = job
        .webhook
        .as_deref()
        .map(|url| webhook::check(&state.config.webhook_hosts, url))
        .transpose()?;
    let engine = Engine::new(options(&job.options));
    let loaded = load(state, TemplateRef::source(job.template)?).await?;
    let compiled = {
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        compile(state, &engine, &loaded).await?
    };
    let id = store::new_id();
    let record = Job::new(id.clone(), job.output, job.items.len(), webhook);
    let status = record.status(state.jobs.ttl());
    state.jobs.insert(record)?;
    let work = Work {
        state: Arc::clone(state),
        id: id.clone(),
        engine,
        compiled,
        output: job.output,
        engine_choice: job.options.engine,
    };
    tokio::spawn(work.run(job.items));
    let location = HeaderValue::from_str(&format!("/v1/jobs/{id}")).map_err(ApiError::internal)?;
    Ok((
        StatusCode::ACCEPTED,
        [(header::LOCATION, location)],
        Json(status),
    )
        .into_response())
}

/// A job running in the background.
struct Work {
    state: Arc<AppState>,
    id: String,
    engine: Engine,
    compiled: Arc<CompiledTemplate>,
    output: Output,
    engine_choice: String,
}

impl Work {
    /// Renders the items one after another, each holding a render permit
    /// like a synchronous request. Stops when the job is deleted.
    async fn run(self, items: Vec<Value>) {
        let state = &self.state;
        for (index, data) in items.into_iter().enumerate() {
            let outcome = self.item(data).await;
            let item = match outcome {
                Ok(made) => Item::Done(made),
                Err(error) => Item::Failed {
                    status: error.status(),
                    error: error.to_json(),
                },
            };
            if state
                .jobs
                .with(&self.id, |job| job.items[index] = item)
                .is_err()
            {
                tracing::info!(job = self.id, "job deleted before it finished");
                return;
            }
        }
        let has_webhook = state
            .jobs
            .with(&self.id, |job| {
                job.finish();
                job.webhook.is_some()
            })
            .unwrap_or(false);
        if has_webhook {
            webhook::deliver(state, &self.id).await;
        }
    }

    async fn item(&self, data: Value) -> Result<Made, ApiError> {
        let state = Arc::clone(&self.state);
        let (engine, compiled) = (self.engine.clone(), Arc::clone(&self.compiled));
        let (output, choice) = (self.output, self.engine_choice.clone());
        let produced = deadline(self.state.config.timeout, async move {
            let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
            produce(&state, &engine, &compiled, data, output, &choice).await
        })
        .await?;
        Ok(Made {
            body: produced.body.into(),
            content_type: produced.content_type,
            extension: produced.extension,
            engine: produced.engine,
            fallback: produced.fallback,
            warnings: produced.warnings,
        })
    }
}

/// `GET /v1/jobs/{id}`
pub(crate) async fn status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let ttl = state.jobs.ttl();
    Ok(Json(state.jobs.with(&id, |job| job.status(ttl))?))
}

/// `GET /v1/jobs/{id}/items/{index}`: one item's file, or the error it
/// failed with.
pub(crate) async fn item(
    State(state): State<Arc<AppState>>,
    Path((id, index)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let index: usize = index
        .parse()
        .map_err(|_| ApiError::bad_request(format!("\"{index}\" is not an item number")))?;
    state.jobs.with(&id, |job| match job.items.get(index) {
        None => Err(ApiError::not_found(format!(
            "job \"{id}\" has {} items, numbered from 0",
            job.items.len()
        ))),
        Some(Item::Pending) => Err(ApiError::conflict_state(format!(
            "item {index} is not rendered yet"
        ))),
        Some(Item::Failed { status, error }) => Ok((*status, Json(error.clone())).into_response()),
        Some(Item::Done(made)) => {
            let disposition = format!("attachment; filename=\"{index}.{}\"", made.extension);
            Ok((
                [
                    (header::CONTENT_TYPE, made.content_type.to_string()),
                    (header::CONTENT_DISPOSITION, disposition),
                ],
                made.body.clone(),
            )
                .into_response())
        }
    })?
}

/// `GET /v1/jobs/{id}/result`: a ZIP of the files that were made, named by
/// item number, and `job.json` (the status, with the errors).
pub(crate) async fn result(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let ttl = state.jobs.ttl();
    let (files, status) = state.jobs.with(&id, |job| {
        if !job.is_finished() {
            return Err(ApiError::conflict_state(format!(
                "job \"{id}\" is still running"
            )));
        }
        let width = job.items.len().saturating_sub(1).to_string().len();
        let files: Vec<(String, Bytes)> = job
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match item {
                Item::Done(made) => Some((
                    format!("{index:0width$}.{}", made.extension),
                    made.body.clone(),
                )),
                Item::Pending | Item::Failed { .. } => None,
            })
            .collect();
        Ok((files, job.status(ttl)))
    })??;
    let zip = tokio::task::spawn_blocking(move || zip_files(&files, &status))
        .await
        .map_err(ApiError::internal)??;
    let disposition = format!("attachment; filename=\"{id}.zip\"");
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        zip,
    )
        .into_response())
}

fn zip_files(files: &[(String, Bytes)], status: &Value) -> Result<Vec<u8>, ApiError> {
    use zip::write::SimpleFileOptions;
    // DOCX and PDF are compressed already.
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let status = serde_json::to_vec_pretty(status).map_err(ApiError::internal)?;
    let entries = files
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_ref()))
        .chain(std::iter::once(("job.json", status.as_slice())));
    for (name, body) in entries {
        writer
            .start_file(name, stored)
            .map_err(ApiError::internal)?;
        writer.write_all(body).map_err(ApiError::internal)?;
    }
    Ok(writer.finish().map_err(ApiError::internal)?.into_inner())
}

/// `DELETE /v1/jobs/{id}`: forgets a job; a running one stops after its
/// current item.
pub(crate) async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state.jobs.remove(&id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!("no job \"{id}\"")))
    }
}
