//! Deck → Typst source: one page per slide, its background, then the
//! master's and layout's own shapes and the slide's shapes on top.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use super::colour::{self, Palette};
use super::shape::Transform;
use super::{Deck, Features, Files, Layer, Slide};
use crate::fonts::FontSet;
use crate::parse::media::{IMAGE_FORMATS, METAFILE_FORMATS, metafile_svg};
use crate::xml::Element;

pub struct Generated {
    pub source: String,
    /// Pictures the markup uses, by virtual path.
    pub files: Files,
    /// Fonts replaced by another family (`from → to`).
    pub substitutions: BTreeSet<String>,
    pub approximations: Features,
    pub unsupported: Features,
}

pub(super) struct Render<'a> {
    pub deck: &'a Deck,
    pub fonts: &'a FontSet,
    pub out: String,
    pub files: Files,
    /// Image part → virtual path.
    media: HashMap<String, String>,
    pub substitutions: BTreeSet<String>,
    pub approximations: Features,
    pub unsupported: Features,
}

/// What a shape is drawn for: the slide being printed, the part whose
/// relationships its pictures use, and the colours it resolves with.
#[derive(Clone, Copy)]
pub(super) struct Ctx<'a> {
    pub slide: &'a Slide,
    pub layer: &'a Layer,
    pub palette: &'a Palette,
}

pub fn generate(deck: &Deck, fonts: &FontSet) -> Generated {
    let mut r = Render {
        deck,
        fonts,
        out: String::new(),
        files: Files::new(),
        media: HashMap::new(),
        substitutions: BTreeSet::new(),
        approximations: Features::new(),
        unsupported: Features::new(),
    };
    let _ = writeln!(
        r.out,
        "#set page(width: {}, height: {}, margin: 0pt)\n\
         #set text(hyphenate: false, lang: \"vi\", top-edge: \"ascender\", bottom-edge: \"descender\")\n\
         #set par(spacing: 0pt, leading: 0pt, justify: false)\n\
         #set block(spacing: 0pt)",
        pt(deck.width),
        pt(deck.height)
    );
    for slide in &deck.slides {
        r.slide(slide);
    }
    if deck.slides.is_empty() {
        // Nothing to print: one blank page, as a PDF needs a page.
        r.out.push_str("#box()\n");
    }
    Generated {
        source: r.out,
        files: r.files,
        substitutions: r.substitutions,
        approximations: r.approximations,
        unsupported: r.unsupported,
    }
}

impl<'a> Render<'a> {
    fn slide(&mut self, slide: &'a Slide) {
        let palette = &slide.palette;
        let layers: Vec<&Layer> = [
            Some(&slide.layer),
            slide.layout.as_deref(),
            slide.master.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let background = layers
            .iter()
            .find_map(|l| Some((*l, l.root.child("cSld")?.child("bg")?)));
        let mut picture = None;
        let fill = match background {
            Some((layer, bg)) => {
                let ctx = Ctx {
                    slide,
                    layer,
                    palette,
                };
                match self.background(ctx, bg) {
                    super::shape::Fill::Paint(p) => p,
                    super::shape::Fill::Image(path) => {
                        picture = Some(path);
                        "white".to_string()
                    }
                    super::shape::Fill::None => "white".to_string(),
                }
            }
            None => "white".to_string(),
        };
        let _ = writeln!(self.out, "#page(fill: {fill})[");
        if let Some(path) = picture {
            let _ = writeln!(
                self.out,
                "#place(top + left, image({}, width: {}, height: {}, fit: \"stretch\"))",
                string(&path),
                pt(self.deck.width),
                pt(self.deck.height)
            );
        }
        let shows_layout = slide.layer.shows_master_shapes();
        let shows_master = shows_layout
            && slide
                .layout
                .as_ref()
                .is_none_or(|l| l.shows_master_shapes());
        let below: [(Option<&Layer>, bool); 2] = [
            (slide.master.as_deref(), shows_master),
            (slide.layout.as_deref(), shows_layout),
        ];
        for (layer, shown) in below {
            let Some(layer) = layer.filter(|_| shown) else {
                continue;
            };
            let ctx = Ctx {
                slide,
                layer,
                palette,
            };
            if let Some(tree) = layer.tree() {
                self.tree(ctx, tree, Transform::IDENTITY, true);
            }
        }
        let ctx = Ctx {
            slide,
            layer: &slide.layer,
            palette,
        };
        if let Some(tree) = slide.layer.tree() {
            self.tree(ctx, tree, Transform::IDENTITY, false);
        }
        self.out.push_str("]\n");
    }

    /// The family to typeset a PowerPoint font with.
    pub fn family(&mut self, name: Option<&str>) -> String {
        let (family, substituted) = self.fonts.resolve(name);
        if substituted && let Some(name) = name {
            self.substitutions.insert(format!("{name} → {family}"));
        }
        family
    }

    /// The virtual path of the picture a relationship of `layer` points
    /// at, registering its bytes on first use; `None` for a missing part
    /// or a format Typst cannot draw.
    pub fn image(&mut self, layer: &Layer, id: &str) -> Option<String> {
        let part = layer.rels.get(id)?;
        if let Some(path) = self.media.get(part) {
            return Some(path.clone());
        }
        let mut extension = part.rsplit_once('.')?.1.to_ascii_lowercase();
        let mut bytes = self.deck.package.part(part)?.to_vec();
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

    /// A chart's markup at the frame's size; `Err` names what cannot be drawn.
    pub fn chart(
        &mut self,
        ctx: Ctx<'a>,
        data: &Element,
        frame: &super::shape::Frame,
    ) -> Result<String, &'static str> {
        let part = crate::chart::relationship(data)
            .and_then(|id| ctx.layer.rels.get(id))
            .ok_or("charts")?;
        let xml = self.deck.package.part(part).ok_or("charts")?;
        let design = &ctx.slide.design;
        let host = crate::chart::Host {
            fonts: self.fonts,
            palette: ctx.palette,
            major: design.major.as_deref(),
            minor: design.minor.as_deref(),
            size: 18.0,
            cells: None,
        };
        crate::chart::markup(part, xml, frame.w, frame.h, &host)
    }

    /// The colour of a fill-like element, `phClr` taking `placeholder`.
    pub fn colour(
        &self,
        ctx: Ctx<'a>,
        container: &Element,
        placeholder: Option<colour::Paint>,
    ) -> Option<colour::Paint> {
        colour::of(container, ctx.palette, placeholder)
    }
}

/// A length in points.
pub(super) fn pt(value: f64) -> String {
    crate::sheet::layout::pt(value)
}

/// Text as Typst markup (string literals, line breaks kept).
pub(super) fn literal(text: &str) -> String {
    crate::sheet::layout::literal(text)
}

/// A Typst string literal.
pub(super) fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
