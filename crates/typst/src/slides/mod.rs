//! PPTX → Typst: each visible slide becomes a page of the slide's size,
//! its background painted and its shapes placed where PowerPoint puts
//! them (master and layout shapes beneath the slide's own), with text in
//! the styles the placeholders inherit from the layout and master.
//!
//! The subset: rectangles, rounded rectangles, ellipses and lines with
//! solid fills and outlines, text boxes and placeholders (paragraph
//! alignment, indents, spacing, bullets and numbering, fonts, colours,
//! autofit scale, columns), pictures (cropped, rotated), tables with
//! their styles, groups and solid or picture backgrounds. Other shapes,
//! charts, SmartArt, embedded objects, vertical text and media are
//! reported, so `engine=auto` can pass the deck to LibreOffice.

pub(crate) mod colour;
mod geometry;
mod render;
mod shape;
mod table;
mod text;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use bloomcast_ooxml::{Limits, Package, TargetMode};

use crate::Error;
use crate::fonts::FontSet;
use crate::sheet::style::Theme;
use crate::xml::{self, Element};
use colour::Palette;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;

pub fn emu(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().map(|v| v / EMU_PER_POINT)
}

/// A slide, layout or master part with its relationships.
#[derive(Debug)]
pub struct Layer {
    pub part: String,
    pub root: Element,
    /// Relationship id → part name (internal targets only).
    pub rels: HashMap<String, String>,
    /// (relationship type, part name), for the parts a layer depends on.
    kinds: Vec<(String, String)>,
}

impl Layer {
    /// The shape tree (`p:cSld/p:spTree`).
    pub fn tree(&self) -> Option<&Element> {
        self.root.child("cSld")?.child("spTree")
    }

    /// Whether the layer below draws its own shapes on this one.
    pub fn shows_master_shapes(&self) -> bool {
        self.root.attr("showMasterSp") != Some("0")
    }
}

/// What a master's theme gives its slides.
#[derive(Debug)]
pub struct Design {
    pub palette: Palette,
    pub major: Option<String>,
    pub minor: Option<String>,
    /// Theme line, fill and background fill styles (`fmtScheme`).
    pub lines: Vec<Element>,
    pub fills: Vec<Element>,
    pub backgrounds: Vec<Element>,
}

#[derive(Debug)]
pub struct Slide {
    pub layer: Layer,
    pub layout: Option<Rc<Layer>>,
    pub master: Option<Rc<Layer>>,
    pub design: Rc<Design>,
    /// The master's colours with the slide's own colour map, if any.
    pub palette: Palette,
    /// The number PowerPoint prints for it (hidden slides counted).
    pub number: usize,
}

pub struct Deck {
    pub package: Package,
    pub width: f64,
    pub height: f64,
    pub slides: Vec<Slide>,
    /// `p:defaultTextStyle` of the presentation: text outside placeholders.
    pub default_style: Option<Element>,
    /// Table styles by id (`ppt/tableStyles.xml`).
    pub table_styles: HashMap<String, Element>,
    /// The style of tables that name none (`tblStyleLst/@def`).
    pub default_table_style: Option<String>,
}

pub use render::Generated;

/// Reads a rendered PPTX.
pub fn read(pptx: &[u8]) -> Result<Deck, Error> {
    let package =
        Package::read(pptx, &Limits::default()).map_err(|e| Error::Package(e.to_string()))?;
    let main = package
        .main_document()
        .map_err(|e| Error::Package(e.to_string()))?;
    let presentation = load(&package, &main)?.ok_or_else(|| Error::Malformed {
        part: main.clone(),
        message: "missing presentation part".to_string(),
    })?;
    let size = presentation.root.child("sldSz");
    // 10 × 7.5 in when the size is missing, PowerPoint's old default.
    let width = emu(size.and_then(|s| s.attr("cx"))).unwrap_or(720.0);
    let height = emu(size.and_then(|s| s.attr("cy"))).unwrap_or(540.0);
    let first = presentation
        .root
        .attr("firstSlideNum")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1);
    let styles_part = presentation
        .rels
        .values()
        .find(|p| p.ends_with("tableStyles.xml"))
        .and_then(|p| load(&package, p).ok().flatten());
    let default_table_style = styles_part
        .as_ref()
        .and_then(|l| l.root.attr("def"))
        .map(str::to_string);
    let table_styles = styles_part
        .map(|l| {
            l.root
                .elements()
                .filter(|s| s.name == "tblStyle")
                .filter_map(|s| Some((s.attr("styleId")?.to_string(), s.clone())))
                .collect()
        })
        .unwrap_or_default();

    let mut layouts: HashMap<String, Rc<Layer>> = HashMap::new();
    let mut masters: HashMap<String, (Rc<Layer>, Rc<Design>)> = HashMap::new();
    let mut slides = Vec::new();
    // `r:id` and `id` share a local name: the relationship is the one
    // with a value of the form `rIdN`, or the second `id` attribute.
    let entries: Vec<String> = presentation
        .root
        .child("sldIdLst")
        .map(|l| {
            l.elements()
                .filter_map(|s| relationship_id(s).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for (index, rid) in entries.iter().enumerate() {
        let Some(name) = presentation.rels.get(rid) else {
            continue;
        };
        let Some(layer) = load(&package, name)? else {
            continue;
        };
        if layer.root.attr("show") == Some("0") {
            continue;
        }
        let layout = match related(&layer, "/slideLayout") {
            Some(part) => match layouts.get(&part) {
                Some(l) => Some(Rc::clone(l)),
                None => {
                    let loaded = load(&package, &part)?.map(Rc::new);
                    if let Some(l) = &loaded {
                        layouts.insert(part, Rc::clone(l));
                    }
                    loaded
                }
            },
            None => None,
        };
        let master_part = layout.as_ref().and_then(|l| related(l, "/slideMaster"));
        let (master, design) = match master_part {
            Some(part) => match masters.get(&part) {
                Some((m, d)) => (Some(Rc::clone(m)), Rc::clone(d)),
                None => {
                    let master = load(&package, &part)?.map(Rc::new);
                    let design = Rc::new(design(&package, master.as_deref())?);
                    if let Some(m) = &master {
                        masters.insert(part, (Rc::clone(m), Rc::clone(&design)));
                    }
                    (master, design)
                }
            },
            None => (None, Rc::new(design(&package, None)?)),
        };
        let palette = design.palette.with_override(
            layer
                .root
                .child("clrMapOvr")
                .and_then(|o| o.child("overrideClrMapping")),
        );
        slides.push(Slide {
            palette,
            layer,
            layout,
            master,
            design,
            number: first + index,
        });
    }
    let default_style = presentation.root.child("defaultTextStyle").cloned();
    Ok(Deck {
        package,
        width,
        height,
        slides,
        default_style,
        table_styles,
        default_table_style,
    })
}

/// The relationship id of a `p:sldId` (its `r:id`).
fn relationship_id(entry: &Element) -> Option<&str> {
    entry
        .attrs
        .iter()
        .filter(|(k, _)| k == "id")
        .map(|(_, v)| v.as_str())
        .find(|v| !v.chars().all(|c| c.is_ascii_digit()))
}

fn load(package: &Package, name: &str) -> Result<Option<Layer>, Error> {
    let Some(bytes) = package.part(name) else {
        return Ok(None);
    };
    let root = xml::parse(name, bytes)?;
    let internal: Vec<_> = package
        .relationships_of(name)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.mode == TargetMode::Internal)
        .collect();
    Ok(Some(Layer {
        part: name.to_string(),
        root,
        rels: internal
            .iter()
            .map(|r| (r.id.clone(), r.target.clone()))
            .collect(),
        kinds: internal
            .into_iter()
            .map(|r| (r.rel_type, r.target))
            .collect(),
    }))
}

/// The part a layer's relationship of this type points at.
fn related(layer: &Layer, kind: &str) -> Option<String> {
    layer
        .kinds
        .iter()
        .find(|(t, _)| t.ends_with(kind))
        .map(|(_, p)| p.clone())
}

fn design(package: &Package, master: Option<&Layer>) -> Result<Design, Error> {
    let theme = match master.and_then(|m| related(m, "/theme")) {
        Some(part) => load(package, &part)?,
        None => None,
    };
    let root = theme.as_ref().map(|t| &t.root);
    let palette = Palette::new(
        Theme::read(root),
        master.and_then(|m| m.root.child("clrMap")),
    );
    let fonts = root
        .and_then(|t| t.child("themeElements"))
        .and_then(|e| e.child("fontScheme"));
    let face = |kind: &str| {
        fonts
            .and_then(|f| f.child(kind))
            .and_then(|f| f.child("latin"))
            .and_then(|l| l.attr("typeface"))
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    let format = root
        .and_then(|t| t.child("themeElements"))
        .and_then(|e| e.child("fmtScheme"));
    let list = |name: &str| {
        format
            .and_then(|f| f.child(name))
            .map(|l| l.elements().cloned().collect())
            .unwrap_or_default()
    };
    Ok(Design {
        palette,
        major: face("majorFont"),
        minor: face("minorFont"),
        lines: list("lnStyleLst"),
        fills: list("fillStyleLst"),
        backgrounds: list("bgFillStyleLst"),
    })
}

/// Reads and lays out a deck: the Typst source and the pictures it uses.
pub fn generate(deck: &Deck, fonts: &FontSet) -> Generated {
    render::generate(deck, fonts)
}

/// What a feature name reported for a presentation means.
pub fn describe(feature: &str) -> Option<&'static str> {
    Some(match feature {
        "shapes" => "a shape other than a rectangle, rounded rectangle, ellipse or line",
        "charts" => crate::chart::DESCRIPTION,
        "diagrams" => "a SmartArt diagram",
        "ole-objects" => "an embedded object without a picture",
        "vertical-text" => "vertical or stacked text",
        "table-styles" => "a table style the presentation does not define",
        "images" => "a linked picture or one in a format the backend cannot read",
        "ink" => "ink or other content parts",
        _ => return None,
    })
}

/// Files a deck's markup refers to, by virtual path.
pub type Files = BTreeMap<String, Vec<u8>>;

/// Set of feature names.
pub type Features = BTreeSet<&'static str>;
