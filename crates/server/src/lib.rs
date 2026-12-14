//! bloomcast HTTP server (`docs/en/guide/api.md` §REST): render inline templates to
//! DOCX, or to PDF through a converter (Gotenberg in v0.1).
//!
//! Routes: `GET /healthz`, `GET /openapi.json`, `POST /v1/render`,
//! `/v1/lint`, `/v1/schema`, `/v1/templates` (stored, versioned
//! templates, when `Config::template_dir` is set) and `/v1/jobs` (batches
//! rendered in the background, ADR 0006) and `GET /v1/stats` (PDF backend
//! and fallback counters). Requests are JSON
//! (`template.inline` is base64, or `template.id`) or multipart.

mod cache;
mod error;
mod handlers;
mod jobs;
mod request;
mod stats;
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
use bloomcast_convert::Router as Converters;
use cache::Cache;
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
    /// How long a finished job and its files are kept.
    pub job_ttl: Duration,
    /// Most data items in one job.
    pub max_job_items: usize,
    /// Most jobs kept at once (running or not expired).
    pub max_jobs: usize,
    /// Hosts a job's webhook may call (`*`: any); empty turns webhooks off.
    pub webhook_hosts: Vec<String>,
    /// Signs webhook bodies (`X-Bloomcast-Signature: sha256=<HMAC>`).
    pub webhook_secret: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_body_bytes: 50 * 1024 * 1024,
            timeout: Duration::from_secs(60),
            api_key: None,
            template_dir: None,
            job_ttl: Duration::from_secs(3600),
            max_job_items: 1000,
            max_jobs: 100,
            webhook_hosts: Vec::new(),
            webhook_secret: None,
        }
    }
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
    jobs: jobs::Jobs,
    /// PDF backend and fallback counters (`/v1/stats`).
    stats: stats::Stats,
    /// Calls webhooks.
    http: reqwest::Client,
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
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(jobs::WEBHOOK_TIMEOUT)
        .build()
        .map_err(std::io::Error::other)?;
    let state = Arc::new(AppState {
        jobs: jobs::Jobs::new(config.job_ttl, config.max_jobs),
        stats: stats::Stats::default(),
        http,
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
        .route("/v1/stats", get(handlers::stats))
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
        .route("/v1/jobs", post(jobs::create))
        .route("/v1/jobs/{id}", get(jobs::status).delete(jobs::delete))
        .route("/v1/jobs/{id}/items/{index}", get(jobs::item))
        .route("/v1/jobs/{id}/result", get(jobs::result))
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
