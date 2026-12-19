//! `bloomcast-server`: configured with environment variables.
//!
//! | Variable | Default | |
//! |---|---|---|
//! | `BLOOMCAST_ADDR` | `0.0.0.0:8080` | listen address |
//! | `BLOOMCAST_GOTENBERG_URL` | (none) | LibreOffice backend, e.g. `http://gotenberg:3000` |
//! | `BLOOMCAST_FONT_DIR` | (none) | enables the in-process Typst backend (`engine=typst`) with the fonts in this folder |
//! | `BLOOMCAST_AUTO_ORDER` | `typst,libreoffice` | backends `engine=auto` tries, in order; the next one takes over when one cannot convert a document |
//! | `BLOOMCAST_MAX_BODY_MB` | `50` | request body limit |
//! | `BLOOMCAST_TIMEOUT_SECS` | `60` | time limit per request |
//! | `BLOOMCAST_API_KEY` | (none: open) | `Authorization: Bearer <key>` on `/v1/*` |
//! | `BLOOMCAST_TEMPLATE_DIR` | (none) | folder of stored, versioned templates (`/v1/templates`); needs `BLOOMCAST_API_KEY` or `BLOOMCAST_ALLOW_ANONYMOUS=1` |
//! | `BLOOMCAST_ALLOW_ANONYMOUS` | `0` | `1` lets the server keep stored templates without an API key (anyone who reaches it can change them) |
//! | `BLOOMCAST_JOB_TTL_SECS` | `3600` | how long a finished batch job and its files are kept (`/v1/jobs`) |
//! | `BLOOMCAST_JOB_MAX_ITEMS` | `1000` | most data items in one job |
//! | `BLOOMCAST_JOB_MAX` | `100` | most jobs kept in memory at once |
//! | `BLOOMCAST_JOB_MAX_BYTES` | `1073741824` (1 GiB) | most bytes of job results kept in memory at once |
//! | `BLOOMCAST_WEBHOOK_HOSTS` | (none: webhooks off) | comma-separated `host`, `host:port` or IP entries job webhooks may call (no port: 80/443), `*` for any; host names resolving to internal addresses are refused |
//! | `BLOOMCAST_WEBHOOK_SECRET` | (none) | signs webhook bodies: `X-Bloomcast-Signature: sha256=<HMAC-SHA256>` |
//! | `MIMALLOC_PURGE_DELAY` | `10` (ms) | `0` returns freed memory to the system at once (less memory, slower on large documents) |

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use bloomcast_convert::{Gotenberg, Router};
use bloomcast_server::{Config, app};

/// mimalloc rather than the system allocator: laying out a large PDF takes a
/// few hundred MB for a moment, which glibc kept after the request ended.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const MIB: usize = 1024 * 1024;

/// The fast in-process backend first; LibreOffice for what it cannot draw.
const DEFAULT_AUTO_ORDER: &str = "typst,libreoffice";

/// Job results kept in memory at most: 1 GiB.
const DEFAULT_JOB_MAX_BYTES: usize = 1024 * MIB;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let addr = env("BLOOMCAST_ADDR").unwrap_or_else(|| "0.0.0.0:8080".to_string());
    let config = Config {
        max_body_bytes: number("BLOOMCAST_MAX_BODY_MB", 50)?.saturating_mul(MIB),
        timeout: Duration::from_secs(number("BLOOMCAST_TIMEOUT_SECS", 60)? as u64),
        api_key: env("BLOOMCAST_API_KEY"),
        template_dir: env("BLOOMCAST_TEMPLATE_DIR").map(std::path::PathBuf::from),
        job_ttl: Duration::from_secs(number("BLOOMCAST_JOB_TTL_SECS", 3600)? as u64),
        max_job_items: number("BLOOMCAST_JOB_MAX_ITEMS", 1000)?,
        max_jobs: number("BLOOMCAST_JOB_MAX", 100)?,
        max_job_bytes: number("BLOOMCAST_JOB_MAX_BYTES", DEFAULT_JOB_MAX_BYTES)?,
        webhook_hosts: env("BLOOMCAST_WEBHOOK_HOSTS")
            .map(|hosts| {
                hosts
                    .split(',')
                    .map(str::trim)
                    .filter(|h| !h.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        webhook_secret: env("BLOOMCAST_WEBHOOK_SECRET"),
        allow_anonymous: flag("BLOOMCAST_ALLOW_ANONYMOUS")?,
    };
    config.check()?;
    if config.webhook_hosts.iter().any(|h| h == "*") {
        tracing::warn!(
            "BLOOMCAST_WEBHOOK_HOSTS=*: job webhooks may call any host, internal ones included"
        );
    }
    match &config.template_dir {
        Some(dir) => tracing::info!("stored templates in {}", dir.display()),
        None => tracing::info!("BLOOMCAST_TEMPLATE_DIR is not set: /v1/templates is disabled"),
    }
    let mut converters = Router::default();
    if let Some(url) = env("BLOOMCAST_GOTENBERG_URL") {
        let gotenberg = Gotenberg::new(&url, config.timeout).map_err(|e| e.to_string())?;
        converters = converters.with(Arc::new(gotenberg));
        tracing::info!("PDF through Gotenberg at {url}");
    }
    if let Some(dir) = env("BLOOMCAST_FONT_DIR") {
        let fonts = bloomcast_typst::FontSet::from_dir(std::path::Path::new(&dir))
            .map_err(|e| format!("BLOOMCAST_FONT_DIR {dir}: {e}"))?;
        if fonts.is_empty() {
            return Err(format!(
                "BLOOMCAST_FONT_DIR {dir}: no .ttf/.otf/.ttc fonts found"
            ));
        }
        tracing::info!("Typst backend with fonts from {dir} ({fonts:?})");
        converters = converters.with(Arc::new(bloomcast_typst::TypstConverter::new(fonts)));
    }
    let order = env("BLOOMCAST_AUTO_ORDER").unwrap_or_else(|| DEFAULT_AUTO_ORDER.to_string());
    converters = converters.auto_order(
        order
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
    );
    if !converters.is_empty() {
        let auto: Vec<&str> = converters
            .auto_backends()
            .iter()
            .map(|b| b.name())
            .collect();
        tracing::info!("engine=auto tries {}", auto.join(" → "));
    }
    if converters.is_empty() {
        tracing::warn!(
            "neither BLOOMCAST_GOTENBERG_URL nor BLOOMCAST_FONT_DIR is set: PDF output is disabled"
        );
    }
    if config.api_key.is_none() {
        tracing::warn!("BLOOMCAST_API_KEY is not set: the API is open to anyone who can reach it");
        if config.template_dir.is_some() {
            tracing::warn!(
                "BLOOMCAST_ALLOW_ANONYMOUS=1: anyone who can reach the server may replace or delete stored templates"
            );
        }
    }
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("{addr}: {e}"))?;
    tracing::info!("listening on {addr}");
    let router = app(converters, config)
        .map_err(|e| e.to_string())?
        .layer(tower_http::trace::TraceLayer::new_for_http());
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn number(name: &str, default: usize) -> Result<usize, String> {
    env(name).map_or(Ok(default), |v| {
        v.trim()
            .parse()
            .map_err(|_| format!("{name} must be a whole number, found \"{v}\""))
    })
}

/// `1`/`true`/`yes` or `0`/`false`/`no`; unset is false.
fn flag(name: &str) -> Result<bool, String> {
    match env(name).map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("0" | "false" | "no") => Ok(false),
        Some("1" | "true" | "yes") => Ok(true),
        Some(other) => Err(format!("{name} must be 1 or 0, found \"{other}\"")),
    }
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutting down");
}
