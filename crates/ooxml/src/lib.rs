//! Low-level OOXML package access for bloomcast.
//!
//! Reads an Office package (zip) with safety limits, gives access to parts as bytes,
//! parses `[Content_Types].xml` and relationships, and writes the package back
//! keeping every untouched part byte-identical (raw-copied) and the output
//! deterministic. See `docs/03-architecture.md` §Safety limits.
//!
//! Templates are untrusted input: nothing here panics on bad data, and nothing
//! touches the file system or network.

mod content_types;
mod error;
mod limits;
mod package;
mod part_name;
mod relationships;
mod xml;

pub use content_types::ContentTypes;
pub use error::PackageError;
pub use limits::Limits;
pub use package::Package;
pub use relationships::{Relationship, TargetMode};
