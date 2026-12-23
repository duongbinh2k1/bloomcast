//! Deck → Typst source: one page per slide, its background, then the
//! master's and layout's own shapes and the slide's shapes on top.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use super::shape::Transform;
use super::{Deck, Features, Files, Layer, Parts, Slide, Styles};
use crate::drawingml::{Palette, colour};
use crate::fonts::FontSet;
use crate::markup::{pt, string};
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

/// Why a picture cannot be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImageError {
    /// Its relationship or part is missing from the package.
    Missing,
    /// A format Typst cannot draw, or a metafile that cannot be converted.
    Unreadable,
}

use ImageError::{Missing, Unreadable};

pub(super) struct Render<'a> {
    pub parts: &'a dyn Parts,
    pub styles: &'a Styles,
    pub fonts: &'a FontSet,
    /// Text size where none is given: 18 pt on a slide, 11 pt on a sheet.
    pub text_size: f64,
    /// Before the virtual paths of the pictures it registers.
    media_prefix: &'a str,
    pub out: String,
    pub files: Files,
    /// Image part → virtual path.
    media: HashMap<String, String>,
    pub substitutions: BTreeSet<String>,
    pub approximations: Features,
    pub unsupported: Features,
    /// The text of the Word text boxes to draw, in order, and how many
    /// have been drawn.
    text_boxes: &'a [String],
    text_boxes_drawn: usize,
}

/// What a shape is drawn for: the slide being printed, the part whose
/// relationships its pictures use, and the colours it resolves with.
#[derive(Clone, Copy)]
pub(super) struct Ctx<'a> {
    pub slide: &'a Slide,
    pub layer: &'a Layer,
    pub palette: &'a Palette,
}

impl<'a> Ctx<'a> {
    /// For a style of the theme (a fill or background a shape refers to
    /// by index): its pictures are the theme part's.
    pub fn theme(self) -> Self {
        match self.slide.theme.as_deref() {
            Some(layer) => Ctx { layer, ..self },
            None => self,
        }
    }
}

pub fn generate(deck: &Deck, fonts: &FontSet) -> Generated {
    let mut r = Render::new(&deck.package, &deck.styles, fonts, 18.0, "");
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
        r.slide(slide, (deck.width, deck.height));
    }
    if deck.slides.is_empty() {
        // Nothing to print: one blank page, as a PDF needs a page.
        r.out.push_str("#box()\n");
    }
    r.finish()
}

impl<'a> Render<'a> {
    pub fn new(
        parts: &'a dyn Parts,
        styles: &'a Styles,
        fonts: &'a FontSet,
        text_size: f64,
        media_prefix: &'a str,
    ) -> Self {
        Render {
            parts,
            styles,
            fonts,
            text_size,
            media_prefix,
            out: String::new(),
            files: Files::new(),
            media: HashMap::new(),
            substitutions: BTreeSet::new(),
            approximations: Features::new(),
            unsupported: Features::new(),
            text_boxes: &[],
            text_boxes_drawn: 0,
        }
    }

    /// Draws Word text boxes with `text_boxes`, their text written as
    /// markup, the first box's first.
    pub fn with_text_boxes(self, text_boxes: &'a [String]) -> Self {
        Render { text_boxes, ..self }
    }

    /// The text of the next Word text box.
    pub fn next_text_box(&mut self) -> Option<&'a str> {
        let text = self.text_boxes.get(self.text_boxes_drawn)?;
        self.text_boxes_drawn += 1;
        Some(text)
    }

    /// The source written and what was found writing it.
    pub fn finish(self) -> Generated {
        Generated {
            source: self.out,
            files: self.files,
            substitutions: self.substitutions,
            approximations: self.approximations,
            unsupported: self.unsupported,
        }
    }

    fn slide(&mut self, slide: &'a Slide, (width, height): (f64, f64)) {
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
                pt(width),
                pt(height)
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

    /// The picture of a `blipFill`-like element (its `a:blip`), reported
    /// when it cannot be drawn: one the package lacks (a broken file, shown
    /// by no application) is left out as an approximation; a linked one or
    /// one in a format Typst cannot draw is outside the subset.
    pub fn blip(&mut self, ctx: Ctx<'a>, fill: &Element) -> Option<String> {
        let blip = fill.child("blip");
        let Some(id) = blip.and_then(|b| b.attr("embed")) else {
            if blip.is_some_and(|b| b.attr("link").is_some()) {
                self.unsupported.insert("images");
            } else {
                self.approximations.insert("missing-pictures");
            }
            return None;
        };
        match self.image(ctx.layer, id) {
            Ok(path) => Some(path),
            Err(Missing) => {
                self.approximations.insert("missing-pictures");
                None
            }
            Err(Unreadable) => {
                self.unsupported.insert("images");
                None
            }
        }
    }

    /// The virtual path of the picture a relationship of `layer` points
    /// at, registering its bytes on first use.
    pub fn image(&mut self, layer: &Layer, id: &str) -> Result<String, ImageError> {
        let part = layer.rels.get(id).ok_or(Missing)?;
        if let Some(path) = self.media.get(part) {
            return Ok(path.clone());
        }
        let mut bytes = self.parts.part(part).ok_or(Missing)?.to_vec();
        let mut extension = part
            .rsplit_once('.')
            .ok_or(Unreadable)?
            .1
            .to_ascii_lowercase();
        if METAFILE_FORMATS.contains(&extension.as_str()) {
            bytes = metafile_svg(&bytes).ok_or(Unreadable)?;
            extension = "svg".to_string();
        } else if !IMAGE_FORMATS.contains(&extension.as_str()) {
            return Err(Unreadable);
        }
        let path = format!(
            "{}media/{}.{extension}",
            self.media_prefix,
            self.files.len() + 1
        );
        self.files.insert(path.clone(), bytes);
        self.media.insert(part.clone(), path.clone());
        Ok(path)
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
        let xml = self.parts.part(part).ok_or("charts")?;
        let design = &ctx.slide.design;
        let host = crate::chart::Host {
            fonts: self.fonts,
            palette: ctx.palette,
            major: design.major.as_deref(),
            minor: design.minor.as_deref(),
            size: self.text_size,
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
