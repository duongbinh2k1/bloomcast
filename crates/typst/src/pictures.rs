//! The picture formats Typst draws, and metafiles converted to one.

/// Image formats Typst can draw, by file extension.
pub(crate) const IMAGE_FORMATS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];
/// Windows metafiles, drawn after conversion to SVG.
pub(crate) const METAFILE_FORMATS: [&str; 2] = ["emf", "wmf"];
/// Bounds on one metafile's input and SVG output.
const METAFILE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Whether a part of this name is a picture that can be drawn.
pub(crate) fn is_picture(part: &str) -> bool {
    part.rsplit_once('.').is_some_and(|(_, extension)| {
        let extension = extension.to_ascii_lowercase();
        IMAGE_FORMATS.contains(&extension.as_str())
            || METAFILE_FORMATS.contains(&extension.as_str())
    })
}

/// An EMF or WMF picture as SVG; `None` when it cannot be read.
/// (`crates/typst/fuzz` fuzzes the same call; keep its options in step.)
pub(crate) fn metafile_svg(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut options = metafile::RenderOptions::default();
    options.limits.max_input_bytes = METAFILE_MAX_BYTES;
    options.limits.max_svg_bytes = METAFILE_MAX_BYTES;
    metafile::to_svg(bytes, options)
        .ok()
        .map(|rendered| rendered.svg.into_bytes())
}
