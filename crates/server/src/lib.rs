//! docgen HTTP server (`docs/07-api.md` §REST): render inline templates to
//! DOCX, or to PDF through a converter (Gotenberg in v0.1).
//!
//! Routes: `GET /healthz`, `POST /v1/render`, `POST /v1/lint`. Requests are
//! JSON (`template.inline` is base64) or multipart (`template` file, `data`,
//! `output` and `options` fields).

mod error;
mod handlers;
mod request;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use docgen_convert::Router as Converters;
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
}

#[derive(Debug)]
struct AppState {
    config: Config,
    converters: Converters,
    /// Renders running at once (CPU-bound work on the blocking pool); others
    /// wait, within the request's time limit.
    renders: Semaphore,
}

/// The HTTP application.
pub fn app(converters: Converters, config: Config) -> axum::Router {
    let parallel = std::thread::available_parallelism().map_or(2, usize::from);
    let state = Arc::new(AppState {
        config,
        converters,
        renders: Semaphore::new(parallel),
    });
    let v1 = axum::Router::new()
        .route("/v1/render", post(handlers::render))
        .route("/v1/lint", post(handlers::lint))
        .route("/v1/schema", post(handlers::schema))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            authorize,
        ));
    axum::Router::new()
        .route("/healthz", get(handlers::healthz))
        .merge(v1)
        .layer(DefaultBodyLimit::max(state.config.max_body_bytes))
        .with_state(state)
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
