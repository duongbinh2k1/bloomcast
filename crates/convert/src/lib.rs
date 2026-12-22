//! Converters (`docs/en/guide/pdf.md`): rendered Office files → PDF through
//! replaceable backends: LibreOffice through Gotenberg, and the in-process
//! Typst backend (crate `bloomcast-typst`). `engine=auto` tries them in order
//! and falls back when one cannot convert a document.

mod gotenberg;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub use gotenberg::Gotenberg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    Docx,
    Xlsx,
    Pptx,
}

impl InputFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
        }
    }

    /// The name a converted document goes by, as a backend shows it (a
    /// header printing the file name): it has none of its own.
    pub fn file_name(self) -> String {
        format!("document.{}", self.extension())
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
    /// The document uses features this backend does not draw (another
    /// backend may).
    #[error("{backend} cannot convert this document: {message}")]
    Unsupported {
        backend: &'static str,
        message: String,
        /// Short names of what it cannot lay out (the W201 features, or
        /// the input format); counted per feature by the server.
        features: Vec<&'static str>,
    },
}

/// A backend `engine=auto` passed over before the one that converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub backend: &'static str,
    /// What it could not lay out; empty when it failed for another reason
    /// (time limit, backend error).
    pub features: Vec<&'static str>,
}

/// A PDF and the backend that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub pdf: Vec<u8>,
    pub backend: &'static str,
    /// With `engine=auto`: why earlier backends were passed over.
    pub fallback: Option<String>,
    /// With `engine=auto`: the backends passed over, in order.
    pub skipped: Vec<Skipped>,
}

pub type ConvertFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<u8>, ConvertError>> + Send + 'a>>;

/// A feature of a document a backend cannot lay out, found without
/// converting it (W201 in the lint report).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub backend: &'static str,
    /// Short name, as in `ConvertError::Unsupported`.
    pub feature: &'static str,
    /// What it is, for template authors.
    pub description: &'static str,
    /// What exactly, when the backend can tell (for `formulas`: the
    /// functions or references it cannot compute).
    pub detail: Option<String>,
    /// With `engine=auto`, the backend tried next (set by `Router::gaps`);
    /// `None` when no other backend is configured, so the PDF fails.
    pub next: Option<&'static str>,
}

/// A PDF backend.
pub trait Converter: Send + Sync {
    /// Name used in `engine=` and the `X-Bloomcast-Engine` header.
    fn name(&self) -> &'static str;
    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_>;
    /// Features of a DOCX this backend cannot lay out, as far as can be told
    /// without converting it (CPU-bound). Backends that take any DOCX have
    /// none.
    fn gaps(&self, _docx: &[u8]) -> Vec<Gap> {
        Vec::new()
    }
}

/// Picks a backend: the one asked for by name, or for `"auto"` each in the
/// auto order until one converts the document.
#[derive(Clone, Default)]
pub struct Router {
    backends: Vec<Arc<dyn Converter>>,
    /// Backend names `auto` tries, in order; empty = registration order.
    auto_order: Vec<String>,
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

    /// Order in which `auto` tries the backends; names not configured are
    /// ignored, and configured backends left out are never tried by `auto`.
    #[must_use]
    pub fn auto_order<S: Into<String>>(mut self, names: impl IntoIterator<Item = S>) -> Self {
        self.auto_order = names.into_iter().map(Into::into).collect();
        self
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.backends.iter().map(|b| b.name()).collect()
    }

    /// The backends `auto` tries, in order.
    pub fn auto_backends(&self) -> Vec<Arc<dyn Converter>> {
        let ordered: Vec<Arc<dyn Converter>> = self
            .auto_order
            .iter()
            .filter_map(|name| self.backends.iter().find(|b| b.name() == name).cloned())
            .collect();
        if ordered.is_empty() {
            self.backends.clone()
        } else {
            ordered
        }
    }

    /// What the backends `auto` tries cannot lay out in `docx`, each with
    /// the backend `auto` goes on to.
    pub fn gaps(&self, docx: &[u8]) -> Vec<Gap> {
        let backends = self.auto_backends();
        let mut gaps = Vec::new();
        for (i, backend) in backends.iter().enumerate() {
            let next = backends.get(i + 1).map(|b| b.name());
            gaps.extend(
                backend
                    .gaps(docx)
                    .into_iter()
                    .map(|gap| Gap { next, ..gap }),
            );
        }
        gaps
    }

    /// The backend for `engine`; for `"auto"`, the first one `auto` tries.
    pub fn pick(&self, engine: &str) -> Result<Arc<dyn Converter>, ConvertError> {
        let found = if engine == "auto" {
            self.auto_backends().first().cloned()
        } else {
            self.backends.iter().find(|b| b.name() == engine).cloned()
        };
        found.ok_or_else(|| {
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

impl Router {
    /// Converts with the backend `engine` names, or for `"auto"` with each
    /// backend in the auto order until one succeeds (the last one's error is
    /// returned if none does).
    pub async fn convert(
        &self,
        engine: &str,
        input: Vec<u8>,
        request: ConvertRequest,
    ) -> Result<Converted, ConvertError> {
        if engine != "auto" {
            let backend = self.pick(engine)?;
            let pdf = backend.convert(input, request).await?;
            return Ok(Converted {
                pdf,
                backend: backend.name(),
                fallback: None,
                skipped: Vec::new(),
            });
        }
        let candidates = self.auto_backends();
        let Some((last, earlier)) = candidates.split_last() else {
            return Err(self.pick(engine).err().unwrap_or_else(|| {
                ConvertError::Unavailable("PDF conversion is not configured".to_string())
            }));
        };
        let mut skipped = Vec::new();
        for backend in earlier {
            match backend.convert(input.clone(), request).await {
                Ok(pdf) => return Ok(converted(pdf, backend.name(), skipped)),
                Err(error) => skipped.push((backend.name(), error)),
            }
        }
        let pdf = last.convert(input, request).await?;
        Ok(converted(pdf, last.name(), skipped))
    }
}

fn converted(
    pdf: Vec<u8>,
    backend: &'static str,
    errors: Vec<(&'static str, ConvertError)>,
) -> Converted {
    let fallback = (!errors.is_empty()).then(|| {
        errors
            .iter()
            .map(|(_, error)| error.to_string())
            .collect::<Vec<_>>()
            .join("; ")
    });
    let skipped = errors
        .into_iter()
        .map(|(backend, error)| Skipped {
            backend,
            features: match error {
                ConvertError::Unsupported { features, .. } => features,
                _ => Vec::new(),
            },
        })
        .collect();
    Converted {
        pdf,
        backend,
        fallback,
        skipped,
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
