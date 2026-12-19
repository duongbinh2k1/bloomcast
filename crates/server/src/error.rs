//! Error answers: `{"code", "message", "errors"?, "warnings"?}`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bloomcast_convert::ConvertError;
use bloomcast_core::{CoreError, Diagnostic};
use serde_json::json;

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: String,
    message: String,
    diagnostics: Vec<Diagnostic>,
}

impl ApiError {
    fn new(status: StatusCode, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            diagnostics: Vec::new(),
        }
    }

    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "BAD_REQUEST", message)
    }

    pub(crate) fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
    }

    /// The diagnostics of a template that does not compile.
    pub(crate) fn template_diagnostics(&self) -> Option<&[Diagnostic]> {
        let is_template = self.code.starts_with('E') && !self.diagnostics.is_empty();
        is_template.then_some(self.diagnostics.as_slice())
    }

    pub(crate) fn is_not_found(&self) -> bool {
        self.status == StatusCode::NOT_FOUND
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "CONFLICT", message)
    }

    pub(crate) fn store_unavailable() -> Self {
        Self::new(
            StatusCode::NOT_IMPLEMENTED,
            "STORE_UNAVAILABLE",
            "template storage is not configured (set BLOOMCAST_TEMPLATE_DIR); send template.inline instead",
        )
    }

    pub(crate) fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "missing or wrong API key (Authorization: Bearer <key>)",
        )
    }

    pub(crate) fn unsupported_media_type() -> Self {
        Self::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
            "send application/json or multipart/form-data",
        )
    }

    pub(crate) fn timeout() -> Self {
        Self::new(
            StatusCode::GATEWAY_TIMEOUT,
            "TIMEOUT",
            "the request took longer than the time limit",
        )
    }

    /// Details go to the log, not to the client.
    pub(crate) fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!("internal error: {detail}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "internal error (see the server log)",
        )
    }

    /// A body the server would not read in full (size limit) or could not read.
    pub(crate) fn body(status: StatusCode, message: impl Into<String>) -> Self {
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            Self::new(
                status,
                "TOO_LARGE",
                "the request body is larger than the server allows",
            )
        } else {
            Self::bad_request(message)
        }
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        if let CoreError::Internal(detail) = &error {
            return Self::internal(detail);
        }
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let code = error.code();
        let message = error.to_string();
        let diagnostics = match error {
            CoreError::Template(diagnostics) => diagnostics,
            _ => Vec::new(),
        };
        Self {
            status,
            code: code.to_string(),
            message,
            diagnostics,
        }
    }
}

impl From<ConvertError> for ApiError {
    fn from(error: ConvertError) -> Self {
        let (status, code) = match &error {
            ConvertError::Unavailable(_) => (StatusCode::NOT_IMPLEMENTED, "PDF_UNAVAILABLE"),
            ConvertError::Timeout { .. } => (StatusCode::GATEWAY_TIMEOUT, "TIMEOUT"),
            ConvertError::Backend { .. } => (StatusCode::BAD_GATEWAY, "CONVERTER_FAILED"),
            // The engine asked for by name cannot draw this document.
            ConvertError::Unsupported { .. } => {
                (StatusCode::UNPROCESSABLE_ENTITY, "UNSUPPORTED_BY_ENGINE")
            }
        };
        Self::new(status, code, error.to_string())
    }
}

impl ApiError {
    pub(crate) fn status(&self) -> StatusCode {
        self.status
    }

    /// The answer's body: `{"code", "message", "errors"?, "warnings"?}`.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let mut body = json!({"code": self.code, "message": self.message});
        if !self.diagnostics.is_empty() {
            let (errors, warnings): (Vec<&Diagnostic>, Vec<&Diagnostic>) =
                self.diagnostics.iter().partition(|d| d.is_error());
            body["errors"] = json!(errors);
            body["warnings"] = json!(warnings);
        }
        body
    }

    pub(crate) fn conflict_state(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "NOT_READY", message)
    }

    pub(crate) fn too_many_jobs(limit: usize) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_JOBS",
            format!(
                "the server already keeps {limit} jobs; fetch or delete finished ones, or wait until they expire"
            ),
        )
    }

    /// The results jobs keep in memory reached `BLOOMCAST_JOB_MAX_BYTES`.
    pub(crate) fn jobs_memory_full(limit: usize) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "JOBS_MEMORY_FULL",
            format!(
                "job results already fill the {limit} bytes the server keeps in memory; fetch and delete finished jobs, or wait until they expire"
            ),
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = self.to_json();
        (self.status, Json(body)).into_response()
    }
}
