//! `/v1/templates`: stored, versioned templates (`docs/en/guide/api.md` §Templates).
//! An upload is compiled first; a template with errors is not stored.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use bloomcast_core::{DocumentKind, Engine, Options};
use bloomcast_ooxml::{Limits, Package};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::{Loaded, compile, deadline, lint_report};
use crate::request::decode_base64;
use crate::store::{Added, Mode, VersionInfo, check_id, sha256_hex};
use crate::{ApiError, AppState};

const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

#[derive(Debug, Deserialize)]
pub(crate) struct VersionQuery {
    version: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonUpload {
    id: Option<String>,
    /// Base64 .docx.
    inline: String,
}

/// An uploaded template: JSON `{"id"?, "inline"}` or multipart `id` and
/// `template` fields.
struct Upload {
    id: Option<String>,
    bytes: Vec<u8>,
}

impl Upload {
    async fn read(request: Request) -> Result<Self, ApiError> {
        let content_type = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if content_type.starts_with("application/json") {
            let body = Bytes::from_request(request, &())
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
            let upload: JsonUpload = serde_json::from_slice(&body)
                .map_err(|e| ApiError::bad_request(format!("invalid request: {e}")))?;
            Ok(Self {
                id: upload.id,
                bytes: decode_base64("inline", &upload.inline)?,
            })
        } else if content_type.starts_with("multipart/form-data") {
            let mut form = Multipart::from_request(request, &())
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
            let (mut id, mut bytes) = (None, None);
            while let Some(field) = form
                .next_field()
                .await
                .map_err(|e| ApiError::body(e.status(), e.body_text()))?
            {
                let name = field.name().unwrap_or_default().to_string();
                let value = field
                    .bytes()
                    .await
                    .map_err(|e| ApiError::body(e.status(), e.body_text()))?;
                match name.as_str() {
                    "id" => id = Some(String::from_utf8_lossy(&value).trim().to_string()),
                    "template" => bytes = Some(value.to_vec()),
                    other => {
                        return Err(ApiError::bad_request(format!("unknown field \"{other}\"")));
                    }
                }
            }
            Ok(Self {
                id,
                bytes: bytes
                    .ok_or_else(|| ApiError::bad_request("missing \"template\" file field"))?,
            })
        } else {
            Err(ApiError::unsupported_media_type())
        }
    }
}

/// `POST /v1/templates`: a new template, version 1. Without an `id`, one
/// is made from the content (`t-` + 12 hex digits of its SHA-256).
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Response, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        let state = work;
        let upload = Upload::read(request).await?;
        let id = match upload.id {
            Some(id) => id,
            None => format!("t-{}", &sha256_hex(&upload.bytes)[..12]),
        };
        store_version(&state, id, upload.bytes, Mode::Create).await
    })
    .await
}

/// `PUT /v1/templates/{id}`: the next version. The same bytes as the
/// latest version store nothing and answer 200 with `"unchanged": true`.
pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Response, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        let state = work;
        let upload = Upload::read(request).await?;
        if upload.id.as_ref().is_some_and(|given| *given != id) {
            return Err(ApiError::bad_request(
                "the \"id\" field differs from the id in the path",
            ));
        }
        store_version(&state, id, upload.bytes, Mode::Update).await
    })
    .await
}

async fn store_version(
    state: &Arc<AppState>,
    id: String,
    bytes: Vec<u8>,
    mode: Mode,
) -> Result<Response, ApiError> {
    check_id(&id)?;
    state.store()?;
    let bytes: Arc<[u8]> = bytes.into();
    let loaded = Loaded::inline(Arc::clone(&bytes), sha256_hex(&bytes));
    let engine = Engine::new(Options::default());
    let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
    // Errors stop the upload (422, as for a render).
    let compiled = compile(state, &engine, &loaded).await?;
    let lint = lint_report(state, &engine, &loaded, Value::Null).await?;
    let stored = Arc::clone(state);
    let (id_for_store, kind) = (id.clone(), compiled.kind);
    let added =
        tokio::task::spawn_blocking(move || stored.store()?.add(&id_for_store, &bytes, kind, mode))
            .await
            .map_err(ApiError::internal)??;
    let (status, info, unchanged) = match added {
        Added::New(info) => (StatusCode::CREATED, info, false),
        Added::Unchanged(info) => (StatusCode::OK, info, true),
    };
    let mut body = version_json(&id, &info);
    body["unchanged"] = json!(unchanged);
    body["lint"] = lint;
    body["schema"] = compiled.schema();
    let mut response = (status, Json(body)).into_response();
    if status == StatusCode::CREATED {
        let location = format!("/v1/templates/{id}");
        if let Ok(value) = HeaderValue::from_str(&location) {
            response.headers_mut().insert(header::LOCATION, value);
        }
    }
    Ok(response)
}

/// `GET /v1/templates`: every template with its latest version.
pub(crate) async fn list(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let listed = blocking(&state, |state| state.store()?.list()).await?;
    let templates: Vec<Value> = listed
        .iter()
        .map(|(id, latest)| json!({"id": id, "latest": latest}))
        .collect();
    Ok(Json(json!({"templates": templates})))
}

/// `GET /v1/templates/{id}`: its versions, oldest first.
pub(crate) async fn info(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let wanted = id.clone();
    let versions = blocking(&state, move |state| state.store()?.versions(&wanted)).await?;
    let latest = versions.last().map(|v| v.version);
    Ok(Json(
        json!({"id": id, "latest": latest, "versions": versions}),
    ))
}

/// `GET /v1/templates/{id}/schema?version=`.
pub(crate) async fn schema(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<VersionQuery>,
) -> Result<Json<Value>, ApiError> {
    let work = Arc::clone(&state);
    deadline(state.config.timeout, async move {
        let state = work;
        let loaded = crate::handlers::load(
            &state,
            crate::request::Source::Stored {
                id,
                version: query.version,
            },
        )
        .await?;
        let engine = Engine::new(Options::default());
        let _permit = state.renders.acquire().await.map_err(ApiError::internal)?;
        Ok(Json(compile(&state, &engine, &loaded).await?.schema()))
    })
    .await
}

/// `GET /v1/templates/{id}/file?version=`: the .docx as uploaded.
pub(crate) async fn file(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<VersionQuery>,
) -> Result<Response, ApiError> {
    let wanted = id.clone();
    let (info, bytes, kind) = blocking(&state, move |state| {
        let (info, bytes) = state.store()?.read(&wanted, query.version)?;
        let kind = info.kind.unwrap_or_else(|| kind_of(&bytes));
        Ok((info, bytes, kind))
    })
    .await?;
    let (content_type, extension) = match kind {
        DocumentKind::Spreadsheet => (crate::handlers::XLSX_TYPE, "xlsx"),
        DocumentKind::Presentation => (crate::handlers::PPTX_TYPE, "pptx"),
        DocumentKind::Document => (DOCX_TYPE, "docx"),
    };
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    // The id is checked to be [A-Za-z0-9._-], so it is a safe file name.
    let disposition = format!(
        "attachment; filename=\"{id}-v{}.{extension}\"",
        info.version
    );
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    if let Ok(value) = HeaderValue::from_str(&format!("\"{}\"", info.sha256)) {
        headers.insert(header::ETAG, value);
    }
    Ok(response)
}

/// `DELETE /v1/templates/{id}`: the template and all its versions.
pub(crate) async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    blocking(&state, move |state| state.store()?.delete(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What a stored package is, from its main part, for metadata written
/// before the kind was recorded. Stored templates compiled, so they read.
fn kind_of(bytes: &[u8]) -> DocumentKind {
    let main = Package::read(bytes, &Limits::default())
        .and_then(|package| package.main_document())
        .unwrap_or_default();
    if main.starts_with("xl/") {
        DocumentKind::Spreadsheet
    } else if main.starts_with("ppt/") {
        DocumentKind::Presentation
    } else {
        DocumentKind::Document
    }
}

fn version_json(id: &str, info: &VersionInfo) -> Value {
    let mut value = json!(info);
    value["id"] = json!(id);
    value
}

/// Store work (file I/O) on the blocking pool.
async fn blocking<T: Send + 'static>(
    state: &Arc<AppState>,
    work: impl FnOnce(&AppState) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || work(&state))
        .await
        .map_err(ApiError::internal)?
}
