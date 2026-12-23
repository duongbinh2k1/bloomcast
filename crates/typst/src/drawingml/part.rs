//! Parts holding DrawingML: their markup, relationships and pictures, as
//! readers hand them to the renderer (`slides/`).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bloomcast_ooxml::Package;

use crate::pictures::is_picture;
use crate::xml::Element;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;

pub fn emu(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().map(|v| v / EMU_PER_POINT)
}

/// A part holding DrawingML (a slide, layout or master, a worksheet's or a
/// Word drawing) with its relationships.
#[derive(Debug)]
pub struct Layer {
    pub part: String,
    pub root: Element,
    /// Relationship id → part name (internal targets only).
    pub rels: HashMap<String, String>,
    /// (relationship type, part name), for the parts a layer depends on.
    pub kinds: Vec<(String, String)>,
}

impl Layer {
    /// A part read elsewhere (a worksheet's drawing), with its internal
    /// relationships.
    pub fn new(part: String, root: Element, rels: HashMap<String, String>) -> Self {
        Layer {
            part,
            root,
            rels,
            kinds: Vec::new(),
        }
    }
}

/// A layer whose objects are drawn outside a slide, with the pictures they
/// use.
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
        .filter(|part| is_picture(part));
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
