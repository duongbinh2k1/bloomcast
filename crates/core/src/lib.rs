//! bloomcast core: compiles Office templates and renders them with JSON data.
//!
//! This crate must stay free of file and network I/O so it compiles to `wasm32`.
//! Compilation and rendering land in later sprints (see `docs/12-development-plan.md`).

mod comments;
mod compile;
mod diagnostic;
mod error;
pub mod format;
pub mod image;
pub mod ir;
pub mod normalize;
pub mod partial;
pub mod render;
mod richtext;
mod schema;
mod sheet;
mod slide;
pub mod syntax;
mod track_changes;

pub use bloomcast_ooxml as ooxml;
pub use compile::{CompiledPart, CompiledTemplate, Engine, Options, Rendered};
pub use diagnostic::{CODES, Diagnostic, Location, TableCell};
pub use error::CoreError;
pub use partial::PartialResolver;

/// Version of the engine, part of the template cache key.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
