//! Converters (`docs/06-converters.md`): rendered Office files → PDF through
//! replaceable backends. docgen never lays out pages itself (ADR-0004).
//! v0.1 has one backend, LibreOffice through Gotenberg.

mod gotenberg;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub use gotenberg::Gotenberg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    Docx,
}

impl InputFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Pdf,
    /// PDF/A-2b, for archiving.
    PdfA2b,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConvertRequest {
    pub input: InputFormat,
    pub output: OutputFormat,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// No backend with this name, or none configured.
    #[error("{0}")]
    Unavailable(String),
    /// The backend did not answer in time.
    #[error("{backend} did not answer within the time limit")]
    Timeout { backend: &'static str },
    /// The backend failed or could not be reached.
    #[error("{backend} failed: {message}")]
    Backend {
        backend: &'static str,
        message: String,
    },
}

pub type ConvertFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<u8>, ConvertError>> + Send + 'a>>;

/// A PDF backend.
pub trait Converter: Send + Sync {
    /// Name used in `engine=` and the `X-Docgen-Engine` header.
    fn name(&self) -> &'static str;
    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_>;
}

/// Picks a backend: the one asked for by name, or the first configured
/// (`"auto"`). Later versions also weigh the lint report (safe subset → Typst).
#[derive(Clone, Default)]
pub struct Router {
    backends: Vec<Arc<dyn Converter>>,
}

impl Router {
    #[must_use]
    pub fn with(mut self, backend: Arc<dyn Converter>) -> Self {
        self.backends.push(backend);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.backends.is_empty()
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.backends.iter().map(|b| b.name()).collect()
    }

    pub fn pick(&self, engine: &str) -> Result<Arc<dyn Converter>, ConvertError> {
        let found = if engine == "auto" {
            self.backends.first()
        } else {
            self.backends.iter().find(|b| b.name() == engine)
        };
        found.cloned().ok_or_else(|| {
            ConvertError::Unavailable(if self.backends.is_empty() {
                "PDF conversion is not configured on this server".to_string()
            } else {
                format!(
                    "engine \"{engine}\" is not available (available: auto, {})",
                    self.names().join(", ")
                )
            })
        })
    }
}

impl std::fmt::Debug for dyn Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::fmt::Debug for Router {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.names()).finish()
    }
}
