use thiserror::Error;

/// Errors raised while reading or writing an OOXML package.
///
/// Each variant maps to a stable code from `docs/en/guide/templates.md` §9.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// The input is not a zip-based Office package at all.
    #[error("unsupported file format: not an Office Open XML package (save the file as .docx)")]
    NotAPackage,

    /// Legacy binary Office file (OLE2, e.g. Word 97-2003 `.doc`) or an encrypted package.
    #[error(
        "unsupported file format: legacy .doc or encrypted file (save it as an unencrypted .docx)"
    )]
    LegacyOrEncrypted,

    /// A safety limit was exceeded (zip bomb protection, oversized input).
    #[error("package exceeds safety limit `{limit}`: {actual} > {max}")]
    LimitExceeded {
        limit: &'static str,
        actual: u64,
        max: u64,
    },

    /// A zip entry name that could escape the package (zip slip) or is not a valid part name.
    #[error("unsafe or invalid part name: {0:?}")]
    UnsafePath(String),

    /// Two zip entries map to the same part name (part names are case-insensitive).
    #[error("duplicate part name: {0:?}")]
    DuplicatePart(String),

    /// An XML part declares a DOCTYPE (blocked to prevent XXE / entity expansion attacks).
    #[error("XML part {0:?} contains a DOCTYPE declaration, which is not allowed")]
    DoctypeNotAllowed(String),

    /// A required part is missing.
    #[error("required part is missing: {0:?}")]
    MissingPart(String),

    /// An XML part could not be parsed.
    #[error("invalid XML in part {part:?}: {message}")]
    InvalidXml { part: String, message: String },

    /// The zip container is damaged.
    #[error("corrupt package: {0}")]
    Corrupt(String),

    /// An unexpected failure inside bloomcast (a bug), e.g. while writing the zip.
    #[error("internal error: {0}")]
    Internal(String),
}

impl PackageError {
    /// Stable error code shown to users (see `docs/en/guide/templates.md` §9).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAPackage | Self::LegacyOrEncrypted => "E006",
            Self::LimitExceeded { .. } => "E007",
            Self::UnsafePath(_)
            | Self::DuplicatePart(_)
            | Self::DoctypeNotAllowed(_)
            | Self::MissingPart(_)
            | Self::InvalidXml { .. }
            | Self::Corrupt(_) => "E008",
            Self::Internal(_) => "E999",
        }
    }
}
