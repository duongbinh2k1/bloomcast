//! DrawingML objects drawn outside a slide: the picture, shape, group or
//! connector of a worksheet drawing's anchor, or a Word drawing's shape or
//! group, through the same renderer as a slide's, fitted to their box.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use bloomcast_ooxml::Package;

use super::render::{Ctx, Render};
use super::shape::Transform;
use super::{Features, Files, Layer, Parts, Slide, Styles, emu};
use crate::drawingml::Design;
use crate::fonts::FontSet;
use crate::markup::pt;
use crate::parse::media::{IMAGE_FORMATS, METAFILE_FORMATS};
use crate::xml::Element;

/// Excel's text size for a shape whose text gives none.
const SHEET_TEXT_SIZE: f64 = 11.0;

/// What drawing an anchor gave.
pub(crate) struct Drawn {
    /// A `box` of the anchor's size (code mode).
    pub markup: String,
    pub files: Files,
    pub substitutions: BTreeSet<String>,
    pub approximations: Features,
    pub unsupported: Features,
}

/// A part holding DrawingML objects, with its relationships and the
/// pictures its objects use.
#[derive(Debug)]
pub struct DrawingPart {
    pub layer: Layer,
    pub media: BTreeMap<String, Arc<[u8]>>,
}

impl DrawingPart {
    /// `layer` with the pictures its objects refer to (`r:embed`) read
    /// from `package`.
    pub fn new(package: &Package, layer: Layer) -> Self {
        let mut media = BTreeMap::new();
        collect_media(package, &layer, &layer.root, &mut media);
        DrawingPart { layer, media }
    }

    /// The object element `index` of the part's root.
    pub fn anchor(&self, index: usize) -> Option<&Element> {
        self.layer.root.elements().nth(index)
    }
}

/// The pictures `element` and its descendants refer to, by part name.
fn collect_media(
    package: &Package,
    layer: &Layer,
    element: &Element,
    media: &mut BTreeMap<String, Arc<[u8]>>,
) {
    let picture = element
        .attr("embed")
        .and_then(|id| layer.rels.get(id))
        .filter(|part| {
            part.rsplit_once('.').is_some_and(|(_, ext)| {
                let ext = ext.to_ascii_lowercase();
                IMAGE_FORMATS.contains(&ext.as_str()) || METAFILE_FORMATS.contains(&ext.as_str())
            })
        });
    if let Some(part) = picture
        && !media.contains_key(part)
        && let Some(bytes) = package.part(part)
    {
        media.insert(part.clone(), bytes.into());
    }
    for child in element.elements() {
        collect_media(package, layer, child, media);
    }
}

/// Where an anchor's objects come from and how they look.
pub(crate) struct Source<'a> {
    pub parts: &'a dyn Parts,
    /// The drawing part, with the relationships pictures use.
    pub layer: &'a Layer,
    pub design: &'a Arc<Design>,
    pub fonts: &'a FontSet,
    /// Before the virtual paths of the pictures, unique to the part.
    pub media_prefix: &'a str,
    /// The text of Word text boxes (`wps:txbx`), written by the document's
    /// own layout, in the order the boxes come in.
    pub text_boxes: &'a [String],
}

/// The objects of `anchor` (an `xdr:twoCellAnchor` or the like) drawn in
/// a `w` × `h` points box: each object's own frame stretched to it, as
/// Excel sizes an object by its anchor.
pub(crate) fn draw(source: &Source<'_>, anchor: &Element, (w, h): (f64, f64)) -> Drawn {
    let styles = Styles::default();
    let mut render = Render::new(
        source.parts,
        &styles,
        source.fonts,
        SHEET_TEXT_SIZE,
        source.media_prefix,
    )
    .with_text_boxes(source.text_boxes);
    let slide = Slide {
        layer: Layer::new(String::new(), Element::default(), HashMap::new()),
        layout: None,
        master: None,
        theme: None,
        palette: source.design.palette.clone(),
        design: Arc::clone(source.design),
        number: 1,
    };
    let ctx = Ctx {
        slide: &slide,
        layer: source.layer,
        palette: &slide.palette,
    };
    for object in anchor.elements() {
        let Some((x, y, ow, oh)) = frame(object) else {
            continue;
        };
        let (sx, sy) = (
            if ow > 0.0 { w / ow } else { 1.0 },
            if oh > 0.0 { h / oh } else { 1.0 },
        );
        let fit = Transform::new(-x * sx, -y * sy, sx, sy);
        render.element(ctx, object, fit, false);
    }
    let out = render.finish();
    Drawn {
        markup: format!("box(width: {}, height: {})[{}]", pt(w), pt(h), out.source),
        files: out.files,
        substitutions: out.substitutions,
        approximations: out.approximations,
        unsupported: out.unsupported,
    }
}

/// An object's own frame in points (`a:xfrm` offset and size).
fn frame(object: &Element) -> Option<(f64, f64, f64, f64)> {
    let properties = match object.name.as_str() {
        "sp" | "cxnSp" | "pic" | "wsp" => object.child("spPr")?,
        "grpSp" | "wgp" => object.child("grpSpPr")?,
        _ => return None,
    };
    let xfrm = properties.child("xfrm")?;
    let off = xfrm.child("off");
    let ext = xfrm.child("ext");
    Some((
        emu(off.and_then(|o| o.attr("x"))).unwrap_or(0.0),
        emu(off.and_then(|o| o.attr("y"))).unwrap_or(0.0),
        emu(ext.and_then(|e| e.attr("cx"))).unwrap_or(0.0),
        emu(ext.and_then(|e| e.attr("cy"))).unwrap_or(0.0),
    ))
}
