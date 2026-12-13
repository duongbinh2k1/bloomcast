//! Images (`docs/04-template-syntax.md` §6): `{{%name}}` tags, image data
//! from the JSON or a host resolver, and the media parts added to the output.

mod code;
mod drawing;
mod format;
mod media;
mod size;

use std::fmt;

pub use code::CodeKind;
pub(crate) use code::draw as draw_code;
pub use drawing::Sample;
pub(crate) use drawing::inline;
pub(crate) use media::{Media, relative};
pub(crate) use size::Size;

/// Supplies image bytes for `{"ref": "…"}` values. bloomcast-core never reads
/// files or URLs itself; the host decides what a reference means.
pub trait ImageResolver: Send + Sync {
    /// The image bytes (PNG, JPEG, GIF or BMP), or a message saying why not.
    fn resolve(&self, reference: &str) -> Result<Vec<u8>, String>;
}

impl<F> ImageResolver for F
where
    F: Fn(&str) -> Result<Vec<u8>, String> + Send + Sync,
{
    fn resolve(&self, reference: &str) -> Result<Vec<u8>, String> {
        self(reference)
    }
}

impl fmt::Debug for dyn ImageResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ImageResolver")
    }
}
