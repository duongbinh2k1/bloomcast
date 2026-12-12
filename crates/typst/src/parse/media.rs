//! Pictures and line shapes of `w:drawing`, and the image files they use.

use super::Reader;
use crate::drawing::{self, Drawing};
use crate::model::{Anchor, Floating, Image, Inline, Paragraph};
use crate::xml::Element;

/// Image formats Typst can draw, by file extension.
const IMAGE_FORMATS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];

impl Reader<'_> {
    /// A picture in the line or anchored to the paragraph; shapes and
    /// formats Typst cannot draw are reported.
    pub(super) fn drawing(&mut self, element: &Element, current: &mut Paragraph) {
        let picture = match drawing::read(element) {
            Drawing::Picture(picture) => picture,
            Drawing::Line(line, (horizontal, vertical)) => {
                current.anchors.push(Anchor {
                    content: Floating::Line(line),
                    horizontal,
                    vertical,
                });
                return;
            }
            Drawing::Other => {
                self.unsupported.insert("shapes");
                return;
            }
        };
        let Some(path) = self.image_file(&picture.embed) else {
            self.unsupported.insert("images");
            return;
        };
        if picture.wraps_text {
            self.unsupported.insert("text-wrap");
        }
        let image = Image {
            path,
            width: picture.width,
            height: picture.height,
        };
        match picture.anchor {
            None => current.inlines.push(Inline::Image(image)),
            Some((horizontal, vertical)) => current.anchors.push(Anchor {
                content: Floating::Image(image),
                horizontal,
                vertical,
            }),
        }
    }

    /// The virtual path of the image a relationship points at, registering
    /// its bytes on first use; `None` for a missing part or other format.
    fn image_file(&mut self, id: &str) -> Option<String> {
        let part = self.relationships.get(id)?;
        if let Some(path) = self.media.get(part) {
            return Some(path.clone());
        }
        let extension = part.rsplit_once('.')?.1.to_ascii_lowercase();
        if !IMAGE_FORMATS.contains(&extension.as_str()) {
            return None;
        }
        let bytes = self.package.part(part)?.to_vec();
        let path = format!("media/{}.{extension}", self.files.len() + 1);
        self.files.insert(path.clone(), bytes);
        self.media.insert(part.clone(), path.clone());
        Some(path)
    }
}
