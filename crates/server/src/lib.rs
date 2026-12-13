//! docgen HTTP server (`docs/07-api.md` §REST): render inline templates to
//! DOCX, or to PDF through a converter (Gotenberg in v0.1).
//!
//! Routes: `GET /healthz`, `GET /openapi.json`, `POST /v1/render`,
//! `/v1/lint`, `/v1/schema`, and `/v1/templates` (stored, versioned
//! templates, when `Config::template_dir` is set). Requests are JSON
//! (`template.inline` is base64, or `template.id`) or multipart.

mod cache;
mod error;
mod handlers;
mod request;
mod store;
mod templates;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use cache::Cache;
use docgen_convert::Router as Converters;
use store::Store;
use tokio::sync::Semaphore;

pub use error::ApiError;

#[derive(Debug, Clone)]
pub struct Config {
    /// Largest request body (templates and data included).
    pub max_body_bytes: usize,
    /// Time limit for one request: rendering plus conversion.
    pub timeout: Duration,
    /// When set, `/v1/*` needs `Authorization: Bearer <key>`.
    pub api_key: Option<String>,
    /// Folder of stored templates; `None` disables `/v1/templates` (501).
    pub template_dir: Option<PathBuf>,
}

#[derive(Debug)]
struct AppState {
    config: Config,
    converters: Converters,
    /// Renders running at once (CPU-bound work on the blocking pool); others
    /// wait, within the request's time limit.
    renders: Semaphore,
    store: Option<Store>,
    cache: Mutex<Cache>,
}

impl AppState {
    fn store(&self) -> Result<&Store, ApiError> {
        self.store.as_ref().ok_or_else(ApiError::store_unavailable)
    }
}

/// The HTTP application; fails when the template folder cannot be created.
pub fn app(converters: Converters, config: Config) -> std::io::Result<axum::Router> {
    let parallel = std::thread::available_parallelism().map_or(2, usize::from);
    let store = config
        .template_dir
        .as_deref()
        .map(Store::open)
        .transpose()?;
    let state = Arc::new(AppState {
        config,
        converters,
        renders: Semaphore::new(parallel),
        store,
        cache: Mutex::new(Cache::default()),
    });
    let v1 = axum::Router::new()
        .route("/v1/render", post(handlers::render))
        .route("/v1/lint", post(handlers::lint))
        .route("/v1/schema", post(handlers::schema))
        .route(
            "/v1/templates",
            get(templates::list).post(templates::create),
        )
        .route(
            "/v1/templates/{id}",
            get(templates::info)
                .put(templates::update)
                .delete(templates::delete),
        )
        .route("/v1/templates/{id}/schema", get(templates::schema))
        .route("/v1/templates/{id}/file", get(templates::file))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            authorize,
        ));
    Ok(axum::Router::new()
        .route("/healthz", get(handlers::healthz))
        .route("/openapi.json", get(openapi))
        .merge(v1)
        .layer(DefaultBodyLimit::max(state.config.max_body_bytes))
        .with_state(state))
}

/// The OpenAPI 3.1 description of this API (`openapi.json`, kept in step
/// with the routes by a test).
pub const OPENAPI: &str = include_str!("openapi.json");

async fn openapi() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], OPENAPI).into_response()
}

async fn authorize(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if let Some(key) = &state.config.api_key {
        let given = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or_default();
        if !constant_time_eq(given.as_bytes(), key.as_bytes()) {
            return Err(ApiError::unauthorized());
        }
    }
    Ok(next.run(request).await)
}

/// Compares without stopping at the first different byte.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
