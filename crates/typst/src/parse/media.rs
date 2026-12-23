//! Pictures, charts and shapes of `w:drawing`, and the image files they use.

use super::Reader;
use crate::drawing::{self, Drawing, Frame};
use crate::model::{Anchor, ChartPart, Floating, Image, Inline, Paragraph};
use crate::xml::Element;

/// Image formats Typst can draw, by file extension.
pub(crate) const IMAGE_FORMATS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];
/// Windows metafiles, drawn after conversion to SVG.
pub(crate) const METAFILE_FORMATS: [&str; 2] = ["emf", "wmf"];
/// Bounds on one metafile's input and SVG output.
const METAFILE_MAX_BYTES: usize = 16 * 1024 * 1024;

impl Reader<'_> {
    /// A picture, chart or shape in the line or anchored to the paragraph;
    /// what Typst cannot draw is reported.
    pub(super) fn drawing(&mut self, element: &Element, current: &mut Paragraph) {
        let (content, frame) = match drawing::read(element) {
            Drawing::Picture { embed, frame } => {
                let Some(path) = self.image_file(&embed) else {
                    self.unsupported.insert("images");
                    return;
                };
                let image = Image {
                    path,
                    width: frame.width,
                    height: frame.height,
                    chart: None,
                };
                (Floating::Image(image), frame)
            }
            Drawing::Chart { id, frame } => {
                let Some(chart) = self.chart_part(&id) else {
                    return;
                };
                let image = Image {
                    path: String::new(),
                    width: frame.width,
                    height: frame.height,
                    chart: Some(chart),
                };
                (Floating::Image(image), frame)
            }
            Drawing::Shape { graphic, frame } => {
                let Some(shape) = self.shape(graphic, &frame) else {
                    self.unsupported.insert("shapes");
                    return;
                };
                (Floating::Shape(shape), frame)
            }
            Drawing::Other => {
                self.unsupported.insert("shapes");
                return;
            }
        };
        place(current, content, frame);
    }

    /// The chart a relationship points at, if this backend can draw it;
    /// otherwise reported.
    fn chart_part(&mut self, id: &str) -> Option<ChartPart> {
        let found = self.relationships.get(id).and_then(|part| {
            let xml = self.package.part(part)?;
            Some((part.clone(), xml))
        });
        let Some((part, xml)) = found else {
            self.unsupported.insert("charts");
            return None;
        };
        if let Err(feature) = crate::chart::check(&part, xml) {
            self.unsupported.insert(feature);
            return None;
        }
        Some(ChartPart {
            xml: xml.into(),
            theme: self.theme.clone(),
            part,
        })
    }

    /// The virtual path of the image a relationship points at, registering
    /// its bytes on first use; `None` for a missing part or other format.
    pub(super) fn image_file(&mut self, id: &str) -> Option<String> {
        let part = self.relationships.get(id)?;
        if let Some(path) = self.media.get(part) {
            return Some(path.clone());
        }
        let mut extension = part.rsplit_once('.')?.1.to_ascii_lowercase();
        let mut bytes = self.package.part(part)?.to_vec();
        if METAFILE_FORMATS.contains(&extension.as_str()) {
            bytes = metafile_svg(&bytes)?;
            extension = "svg".to_string();
        } else if !IMAGE_FORMATS.contains(&extension.as_str()) {
            return None;
        }
        let path = format!("media/{}.{extension}", self.files.len() + 1);
        self.files.insert(path.clone(), bytes);
        self.media.insert(part.clone(), path.clone());
        Some(path)
    }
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

/// A picture or shape in the line of text, or anchored when it has a
/// position.
pub(super) fn place(current: &mut Paragraph, content: Floating, frame: Frame) {
    match (frame.anchor, content) {
        (None, Floating::Image(image)) => current.inlines.push(Inline::Image(image)),
        (None, Floating::Shape(shape)) => current.inlines.push(Inline::Shape(shape)),
        (Some((horizontal, vertical)), content) => current.anchors.push(Anchor {
            content,
            horizontal,
            vertical,
            wrap: frame.wrap,
        }),
    }
}
