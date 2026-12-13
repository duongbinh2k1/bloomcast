use bloomcast_ooxml::PackageError;

use crate::Diagnostic;
use thiserror::Error;

/// Errors that stop compilation before template diagnostics can be collected.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    #[error(transparent)]
    Package(#[from] PackageError),

    /// An XML part could not be parsed.
    #[error("invalid XML in part {part:?}: {message}")]
    InvalidXml { part: String, message: String },

    /// An engine option is invalid (e.g. delimiters).
    #[error("invalid option: {0}")]
    InvalidOption(String),

    /// The template or the data has errors; warnings follow the errors.
    #[error("{} error(s); first: {}", .0.iter().filter(|d| d.is_error()).count(), .0.first().map(ToString::to_string).unwrap_or_default())]
    Template(Vec<Diagnostic>),

    /// An unexpected failure inside bloomcast (a bug).
    #[error("internal error: {0}")]
    Internal(String),
}

impl CoreError {
    /// Stable error code (see `docs/04-template-syntax.md` §9).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Package(err) => err.code(),
            Self::InvalidXml { .. } => "E008",
            Self::InvalidOption(_) => "E010",
            Self::Template(diagnostics) => diagnostics
                .iter()
                .find(|d| d.is_error())
                .map_or("E999", |d| d.code),
            Self::Internal(_) => "E999",
        }
    }

    pub(crate) fn xml(part: &str, message: impl ToString) -> Self {
        Self::InvalidXml {
            part: part.to_string(),
            message: message.to_string(),
        }
    }
}
