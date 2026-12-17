//! Pictures and line shapes of `w:drawing`, and the image files they use.

use super::Reader;
use crate::drawing::{self, Drawing};
use crate::model::{Anchor, ChartPart, Floating, Image, Inline, Paragraph, Position, Wrap};
use crate::xml::Element;

/// Image formats Typst can draw, by file extension.
pub(crate) const IMAGE_FORMATS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];
/// Windows metafiles, drawn after conversion to SVG.
pub(crate) const METAFILE_FORMATS: [&str; 2] = ["emf", "wmf"];
/// Bounds on one metafile's input and SVG output.
const METAFILE_MAX_BYTES: usize = 16 * 1024 * 1024;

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
                    wrap: None,
                });
                return;
            }
            Drawing::Chart(picture) => {
                let Some(chart) = self.chart_part(&picture.embed) else {
                    return;
                };
                let image = Image {
                    path: String::new(),
                    width: picture.width,
                    height: picture.height,
                    chart: Some(chart),
                };
                place(current, image, picture.anchor, picture.wrap);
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
        let image = Image {
            path,
            width: picture.width,
            height: picture.height,
            chart: None,
        };
        place(current, image, picture.anchor, picture.wrap);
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

    /// A legacy VML picture (`w:pict`, or an embedded object's preview in
    /// `w:object`): a shape in the line of text filled by an image. Other
    /// VML (drawn shapes, groups, text boxes, floating shapes) is reported.
    pub(super) fn vml_picture(&mut self, element: &Element, current: &mut Paragraph) {
        let picture = element
            .elements()
            .find(|e| matches!(e.name.as_str(), "shape" | "rect" | "image"))
            .and_then(|shape| {
                let style = VmlStyle::read(shape.attr("style").unwrap_or_default());
                let data = shape.child("imagedata")?;
                let id = data.attr("id").or_else(|| data.attr("relid"))?;
                (!style.floating).then_some((id, style.width?, style.height?))
            });
        let Some((id, width, height)) = picture else {
            self.unsupported.insert("shapes");
            return;
        };
        let Some(path) = self.image_file(id) else {
            self.unsupported.insert("images");
            return;
        };
        current.inlines.push(Inline::Image(Image {
            path,
            width,
            height,
            chart: None,
        }));
    }

    /// The virtual path of the image a relationship points at, registering
    /// its bytes on first use; `None` for a missing part or other format.
    fn image_file(&mut self, id: &str) -> Option<String> {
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

/// The parts of a VML `style` attribute that place a picture.
#[derive(Debug, Default, PartialEq)]
struct VmlStyle {
    width: Option<f64>,
    height: Option<f64>,
    /// Positioned out of the line of text.
    floating: bool,
}

impl VmlStyle {
    fn read(style: &str) -> Self {
        let mut read = Self::default();
        for declaration in style.split(';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "width" => read.width = css_length(value),
                "height" => read.height = css_length(value),
                "position" => read.floating = value.eq_ignore_ascii_case("absolute"),
                _ => {}
            }
        }
        read
    }
}

/// A CSS length in points (VML writes `pt` mostly; a bare number is pixels).
fn css_length(value: &str) -> Option<f64> {
    let split = value
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor = match unit.trim().to_ascii_lowercase().as_str() {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "px" | "" => 0.75,
        _ => return None,
    };
    let length = number * factor;
    (length.is_finite() && length >= 0.0).then_some(length)
}

/// A picture in the line of text, or anchored when it has a position.
fn place(
    current: &mut Paragraph,
    image: Image,
    anchor: Option<(Position, Position)>,
    wrap: Option<Wrap>,
) {
    match anchor {
        None => current.inlines.push(Inline::Image(image)),
        Some((horizontal, vertical)) => current.anchors.push(Anchor {
            content: Floating::Image(image),
            horizontal,
            vertical,
            wrap,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vml_style_gives_size_and_placement() {
        let style = VmlStyle::read("width:120pt; height:1in;mso-position-horizontal:center");
        assert_eq!(
            style,
            VmlStyle {
                width: Some(120.0),
                height: Some(72.0),
                floating: false,
            }
        );
        assert!(VmlStyle::read("position:absolute;width:10pt;height:10pt").floating);
        assert_eq!(css_length("40"), Some(30.0));
        assert_eq!(css_length("2.54cm"), Some(72.0));
        assert_eq!(css_length("3em"), None);
        assert_eq!(css_length("-"), None);
    }
}
