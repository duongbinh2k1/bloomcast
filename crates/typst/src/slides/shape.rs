//! Shapes on a slide: geometry with its fill and outline, text, pictures,
//! groups and graphic frames (tables; charts and diagrams are reported).
//! Placeholders take their position, text styles and fill from the
//! matching placeholder of the layout, and the layout's from the master.

use std::fmt::Write;

use super::emu;
use super::geometry::{Geometry, dash};
use super::render::{Ctx, Render};
use super::text::TextStyle;
use crate::drawingml::Paint;
use crate::markup::{pt, string};
use crate::xml::Element;

/// Child coordinates → slide coordinates (`slide = offset + scale × child`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    dx: f64,
    dy: f64,
    sx: f64,
    sy: f64,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        dx: 0.0,
        dy: 0.0,
        sx: 1.0,
        sy: 1.0,
    };

    fn apply(self, frame: Frame) -> Frame {
        Frame {
            x: self.dx + self.sx * frame.x,
            y: self.dy + self.sy * frame.y,
            w: self.sx * frame.w,
            h: self.sy * frame.h,
            ..frame
        }
    }

    /// Points scaled by `sx`, `sy` then moved by `dx`, `dy`.
    pub fn new(dx: f64, dy: f64, sx: f64, sy: f64) -> Self {
        Transform { dx, dy, sx, sy }
    }

    /// Then `inner` inside this one.
    fn then(self, inner: Transform) -> Transform {
        Transform {
            dx: self.dx + self.sx * inner.dx,
            dy: self.dy + self.sy * inner.dy,
            sx: self.sx * inner.sx,
            sy: self.sy * inner.sy,
        }
    }
}

/// Where a shape sits, in points, with its rotation (degrees) and flips.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Frame {
    fn read(xfrm: &Element) -> Option<Frame> {
        let off = xfrm.child("off");
        let ext = xfrm.child("ext");
        Some(Frame {
            x: emu(off.and_then(|o| o.attr("x"))).unwrap_or(0.0),
            y: emu(off.and_then(|o| o.attr("y"))).unwrap_or(0.0),
            w: emu(ext?.attr("cx"))?.max(0.0),
            h: emu(ext?.attr("cy"))?.max(0.0),
            rotation: xfrm
                .attr("rot")
                .and_then(|r| r.parse::<f64>().ok())
                .map_or(0.0, |r| r / 60_000.0),
            flip_h: truthy(xfrm.attr("flipH")),
            flip_v: truthy(xfrm.attr("flipV")),
        })
    }
}

pub(super) fn truthy(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

/// A shape's resolved fill.
pub(super) enum Fill {
    None,
    /// A Typst paint (colour or gradient).
    Paint(String),
    /// A picture filling the shape.
    Image(String),
}

const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];

/// The non-visual properties of any kind of shape.
fn non_visual(shape: &Element) -> Option<&Element> {
    shape
        .elements()
        .find(|e| e.name.starts_with("nv") && e.name.ends_with("Pr"))
}

/// A shape's placeholder (`p:nvPr/p:ph`).
pub(super) fn placeholder(shape: &Element) -> Option<&Element> {
    non_visual(shape)?.child("nvPr")?.child("ph")
}

/// Placeholder kinds as layouts and masters match them.
fn kind(ph: &Element, master: bool) -> &str {
    match ph.attr("type").unwrap_or("obj") {
        "ctrTitle" | "title" => "title",
        "subTitle" | "obj" | "body" if master => "body",
        other => other,
    }
}

/// The placeholder of `tree` a slide's (or layout's) placeholder takes
/// after: same index on a layout, else the same kind.
fn matching<'t>(tree: Option<&'t Element>, ph: &Element, master: bool) -> Option<&'t Element> {
    let tree = tree?;
    let shapes: Vec<(&Element, &Element)> = tree
        .elements()
        .filter_map(|s| Some((s, placeholder(s)?)))
        .collect();
    if !master
        && let Some(idx) = ph.attr("idx")
        && let Some((shape, _)) = shapes.iter().find(|(_, p)| p.attr("idx") == Some(idx))
    {
        return Some(shape);
    }
    let wanted = kind(ph, master);
    shapes
        .iter()
        .find(|(_, p)| kind(p, master) == wanted)
        .map(|(s, _)| *s)
}

impl<'a> Render<'a> {
    /// Draws a shape tree's children.
    pub fn tree(&mut self, ctx: Ctx<'a>, tree: &'a Element, transform: Transform, master: bool) {
        for element in tree.elements() {
            self.element(ctx, element, transform, master);
        }
    }

    pub(super) fn element(
        &mut self,
        ctx: Ctx<'a>,
        element: &'a Element,
        transform: Transform,
        master: bool,
    ) {
        // A master's or layout's placeholders are prompts, not drawn.
        if master && placeholder(element).is_some() {
            return;
        }
        match element.name.as_str() {
            // Word's shapes and groups (`wps:wsp`, `wpg:wgp`) are written
            // as a slide's.
            "sp" | "cxnSp" | "wsp" => self.shape(ctx, element, transform),
            "pic" => self.picture(ctx, element, transform),
            "grpSp" | "wgp" => self.group(ctx, element, transform, master),
            "graphicFrame" => self.graphic_frame(ctx, element, transform),
            "AlternateContent" => {
                if let Some(fallback) = element.child("Fallback") {
                    for child in fallback.elements() {
                        self.element(ctx, child, transform, master);
                    }
                }
            }
            "contentPart" => {
                self.unsupported.insert("ink");
            }
            _ => {}
        }
    }

    /// The layout's and master's shapes a placeholder inherits from, the
    /// master's first.
    fn inherited(&self, ctx: Ctx<'a>, shape: &Element) -> Vec<&'a Element> {
        let Some(ph) = placeholder(shape) else {
            return Vec::new();
        };
        let slide = ctx.slide;
        let on_slide = std::ptr::eq(ctx.layer, &slide.layer);
        let layout = if on_slide {
            matching(slide.layout.as_ref().and_then(|l| l.tree()), ph, false)
        } else {
            None
        };
        // The master's placeholder matches the layout's (or this one's).
        let key = layout.and_then(placeholder).unwrap_or(ph);
        let master = matching(slide.master.as_ref().and_then(|m| m.tree()), key, true);
        [master, layout].into_iter().flatten().collect()
    }

    fn shape(&mut self, ctx: Ctx<'a>, shape: &'a Element, transform: Transform) {
        let inherited = self.inherited(ctx, shape);
        let props: Vec<&Element> = inherited
            .iter()
            .copied()
            .chain(std::iter::once(shape))
            .filter_map(|s| s.child("spPr"))
            .collect();
        let Some(frame) = props
            .iter()
            .rev()
            .find_map(|p| p.child("xfrm").and_then(Frame::read))
        else {
            return;
        };
        let frame = transform.apply(frame);
        let style = shape.child("style");
        let geometry = props
            .iter()
            .rev()
            .find_map(|p| Geometry::of(p))
            .unwrap_or(Geometry::RECT);
        let fill = self.fill(ctx, &props, style);
        let stroke = self.stroke(ctx, props.iter().rev().find_map(|p| p.child("ln")), style);
        let mut body = String::new();
        if let Some(drawn) = self.geometry(&geometry, &frame, &fill, stroke.as_deref()) {
            let _ = write!(body, "#place(top + left, {drawn})");
        }
        let [x, y, w, h] = geometry.text_area(frame.w, frame.h);
        let text = if let Some(tx) = shape.child("txBody") {
            let text_style = self.text_style(ctx, shape, &inherited, style);
            let text = self.text_body(ctx, tx, &text_style, w, h);
            if text.is_some() && frame.flip_v {
                self.approximations.insert("flipped-text");
            }
            text
        } else if shape.child("txbx").is_some()
            && let Some(text) = self.next_text_box()
        {
            let bodies: Vec<&Element> = shape.child("bodyPr").into_iter().collect();
            Some(self.text_frame(&bodies, text, w, h))
        } else {
            None
        };
        if let Some(text) = text {
            // Most geometries' text rectangle is the whole frame.
            let offset = if (x, y) == (0.0, 0.0) {
                String::new()
            } else {
                format!("dx: {}, dy: {}, ", pt(x), pt(y))
            };
            let _ = write!(body, "#place(top + left, {offset}{text})");
        }
        if !body.is_empty() {
            self.place(&frame, &body);
        }
    }

    /// The text styles a shape's text takes after.
    fn text_style(
        &self,
        ctx: Ctx<'a>,
        shape: &'a Element,
        inherited: &[&'a Element],
        style: Option<&Element>,
    ) -> TextStyle<'a> {
        let master = ctx.slide.master.as_deref();
        let styles = master
            .and_then(|m| m.root.child("txStyles"))
            .map(|t| t as &Element);
        let base =
            match placeholder(shape).or_else(|| inherited.last().and_then(|s| placeholder(s))) {
                Some(ph) => match ph.attr("type").unwrap_or("obj") {
                    "title" | "ctrTitle" => styles.and_then(|s| s.child("titleStyle")),
                    "dt" | "ftr" | "sldNum" | "hdr" => styles.and_then(|s| s.child("otherStyle")),
                    _ => styles.and_then(|s| s.child("bodyStyle")),
                },
                None => self
                    .styles
                    .default_style
                    .as_ref()
                    .or_else(|| styles.and_then(|s| s.child("otherStyle"))),
            };
        let has_base = base.is_some();
        let mut lists: Vec<&'a Element> = base.into_iter().collect();
        let mut bodies = Vec::new();
        for s in inherited.iter().copied().chain(std::iter::once(shape)) {
            if let Some(tx) = s.child("txBody") {
                if let Some(list) = tx.child("lstStyle") {
                    lists.push(list);
                }
                if let Some(body) = tx.child("bodyPr") {
                    bodies.push(body);
                }
            }
        }
        let font_ref = style.and_then(|s| s.child("fontRef"));
        TextStyle {
            lists,
            bodies,
            font: font_ref
                .and_then(|f| f.attr("idx"))
                .and_then(|idx| match idx {
                    "major" => ctx.slide.design.major.clone(),
                    "minor" => ctx.slide.design.minor.clone(),
                    _ => None,
                }),
            colour: font_ref.and_then(|f| self.colour(ctx, f, None)),
            base: has_base,
            bold: None,
            italic: None,
        }
    }

    /// Places drawn content at a frame, rotated about its centre.
    fn place(&mut self, frame: &Frame, body: &str) {
        let inner = format!(
            "box(width: {}, height: {})[{body}]",
            pt(frame.w),
            pt(frame.h)
        );
        let inner = if frame.rotation.abs() > 0.01 {
            format!(
                "rotate({}deg, origin: center + horizon, reflow: false, {inner})",
                round(frame.rotation)
            )
        } else {
            inner
        };
        let _ = writeln!(
            self.out,
            "#place(top + left, dx: {}, dy: {}, {inner})",
            pt(frame.x),
            pt(frame.y)
        );
    }

    /// A picture recoloured in two colours (`a:duotone`), which Typst
    /// cannot do: painted the colour halfway between them instead, closer
    /// to what Office shows than the picture's own colours.
    fn duotone(
        &mut self,
        ctx: Ctx<'a>,
        fill: &Element,
        placeholder: Option<Paint>,
    ) -> Option<Paint> {
        let duotone = fill.child("blip")?.child("duotone")?;
        let colours: Vec<Paint> = duotone
            .elements()
            .filter_map(|c| crate::drawingml::colour::colour(c, ctx.palette, placeholder))
            .collect();
        let [a, b] = colours.as_slice() else {
            return None;
        };
        self.approximations.insert("picture-effects");
        let mid = |x: u8, y: u8| ((u16::from(x) + u16::from(y)) / 2) as u8;
        Some(Paint {
            rgb: crate::drawingml::Rgb(
                mid(a.rgb.0, b.rgb.0),
                mid(a.rgb.1, b.rgb.1),
                mid(a.rgb.2, b.rgb.2),
            ),
            alpha: (a.alpha + b.alpha) / 2.0,
        })
    }

    /// A shape's fill: its own properties, then the placeholders' it
    /// inherits, then its style's fill reference.
    pub(super) fn fill(
        &mut self,
        ctx: Ctx<'a>,
        props: &[&Element],
        style: Option<&Element>,
    ) -> Fill {
        if let Some(element) = props
            .iter()
            .rev()
            .find_map(|p| p.elements().find(|e| FILLS.contains(&e.name.as_str())))
        {
            return self.fill_element(ctx, element, None);
        }
        let Some(reference) = style.and_then(|s| s.child("fillRef")) else {
            return Fill::None;
        };
        let colour = self.colour(ctx, reference, None);
        let idx = reference
            .attr("idx")
            .and_then(|i| i.parse::<usize>().ok())
            .unwrap_or(0);
        let design = &ctx.slide.design;
        let theme_fill = match idx {
            0 => None,
            1..=999 => design.fills.get(idx - 1),
            _ => design.backgrounds.get(idx - 1001),
        };
        match theme_fill {
            Some(element) => self.fill_element(ctx.theme(), element, colour),
            None => Fill::None,
        }
    }

    /// One fill element (`solidFill`, `gradFill`…).
    pub(super) fn fill_element(
        &mut self,
        ctx: Ctx<'a>,
        element: &Element,
        placeholder: Option<Paint>,
    ) -> Fill {
        match element.name.as_str() {
            "solidFill" => match self.colour(ctx, element, placeholder) {
                Some(p) if !p.invisible() => Fill::Paint(p.markup()),
                _ => Fill::None,
            },
            "gradFill" => self.gradient(ctx, element, placeholder),
            "pattFill" => {
                self.approximations.insert("pattern-fills");
                match element
                    .child("fgClr")
                    .and_then(|c| self.colour(ctx, c, placeholder))
                {
                    Some(p) => Fill::Paint(p.markup()),
                    None => Fill::None,
                }
            }
            "blipFill" => {
                if let Some(paint) = self.duotone(ctx, element, placeholder) {
                    return Fill::Paint(paint.markup());
                }
                if element.child("tile").is_some() {
                    self.approximations.insert("tiled-pictures");
                }
                match self.blip(ctx, element) {
                    Some(path) => Fill::Image(path),
                    None => Fill::None,
                }
            }
            "grpFill" => {
                self.approximations.insert("group-fills");
                Fill::None
            }
            _ => Fill::None,
        }
    }

    fn gradient(&mut self, ctx: Ctx<'a>, element: &Element, placeholder: Option<Paint>) -> Fill {
        let mut stops: Vec<(Paint, f64)> = element
            .child("gsLst")
            .map(|l| {
                l.elements()
                    .filter_map(|gs| {
                        let pos = gs.attr("pos")?.parse::<f64>().ok()? / 1000.0;
                        Some((self.colour(ctx, gs, placeholder)?, pos.clamp(0.0, 100.0)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        stops.sort_by(|a, b| a.1.total_cmp(&b.1));
        match stops.len() {
            0 => return Fill::None,
            1 => return Fill::Paint(stops[0].0.markup()),
            _ => {}
        }
        // PowerPoint holds the first colour before the first stop and the last
        // after the last one; Typst wants stops at 0% and 100%.
        if let Some(first) = stops.first().filter(|s| s.1 > 0.0).cloned() {
            stops.insert(0, (first.0, 0.0));
        }
        if let Some(last) = stops.last().filter(|s| s.1 < 100.0).cloned() {
            stops.push((last.0, 100.0));
        }
        let list = stops
            .iter()
            .map(|(p, pos)| format!("({}, {}%)", p.markup(), round(*pos)))
            .collect::<Vec<_>>()
            .join(", ");
        if element.child("path").is_some() {
            return Fill::Paint(format!("gradient.radial({list})"));
        }
        let angle = element
            .child("lin")
            .and_then(|l| l.attr("ang"))
            .and_then(|a| a.parse::<f64>().ok())
            .map_or(0.0, |a| a / 60_000.0);
        Fill::Paint(format!(
            "gradient.linear({list}, angle: {}deg)",
            round(angle)
        ))
    }

    /// The outline: the shape's `a:ln`, else its style's line reference.
    pub(super) fn stroke(
        &mut self,
        ctx: Ctx<'a>,
        line: Option<&Element>,
        style: Option<&Element>,
    ) -> Option<String> {
        let reference = style.and_then(|s| s.child("lnRef"));
        let ref_colour = reference.and_then(|r| self.colour(ctx, r, None));
        let theme_line = reference
            .and_then(|r| r.attr("idx"))
            .and_then(|i| i.parse::<usize>().ok())
            .filter(|i| *i > 0)
            .and_then(|i| ctx.slide.design.lines.get(i - 1));
        if line.is_none() && theme_line.is_none() {
            return None;
        }
        let pick = |name: &str| {
            line.and_then(|l| l.child(name))
                .or_else(|| theme_line.and_then(|l| l.child(name)))
        };
        if line.is_some_and(|l| l.child("noFill").is_some()) {
            return None;
        }
        let paint = if let Some(fill) = line.and_then(|l| l.child("solidFill")) {
            self.colour(ctx, fill, ref_colour)
        } else if let Some(fill) = line.and_then(|l| l.child("gradFill")) {
            self.approximations.insert("gradient-lines");
            fill.child("gsLst")
                .and_then(|l| l.elements().next())
                .and_then(|gs| self.colour(ctx, gs, ref_colour))
        } else if let Some(theme) = theme_line {
            if theme.child("noFill").is_some() {
                None
            } else {
                theme
                    .child("solidFill")
                    .and_then(|f| self.colour(ctx, f, ref_colour))
                    .or(ref_colour)
            }
        } else {
            None
        }?;
        if paint.invisible() {
            return None;
        }
        let width = emu(line.and_then(|l| l.attr("w")))
            .or_else(|| emu(theme_line.and_then(|l| l.attr("w"))))
            .unwrap_or(0.75);
        let dash = pick("prstDash").and_then(|d| d.attr("val")).and_then(dash);
        if [pick("headEnd"), pick("tailEnd")]
            .into_iter()
            .flatten()
            .any(|e| e.attr("type").is_some_and(|t| t != "none"))
        {
            self.approximations.insert("arrowheads");
        }
        Some(match dash {
            Some(d) => format!(
                "(paint: {}, thickness: {}, dash: \"{d}\")",
                paint.markup(),
                pt(width)
            ),
            None => format!("{} + {}", pt(width), paint.markup()),
        })
    }

    fn picture(&mut self, ctx: Ctx<'a>, pic: &Element, transform: Transform) {
        let inherited = self.inherited(ctx, pic);
        let props: Vec<&Element> = inherited
            .iter()
            .copied()
            .chain(std::iter::once(pic))
            .filter_map(|s| s.child("spPr"))
            .collect();
        let Some(frame) = props
            .iter()
            .rev()
            .find_map(|p| p.child("xfrm").and_then(Frame::read))
        else {
            return;
        };
        let frame = transform.apply(frame);
        let Some(fill) = pic.child("blipFill") else {
            return;
        };
        let Some(path) = self.blip(ctx, fill) else {
            return;
        };
        let crop = |key: &str| {
            fill.child("srcRect")
                .and_then(|r| r.attr(key))
                .and_then(|v| v.parse::<f64>().ok())
                .map_or(0.0, |v| v / 100_000.0)
        };
        let (l, t, r, b) = (crop("l"), crop("t"), crop("r"), crop("b"));
        let full_w = frame.w / (1.0 - l - r).max(0.01);
        let full_h = frame.h / (1.0 - t - b).max(0.01);
        let mut image = format!(
            "image({}, width: {}, height: {}, fit: \"stretch\")",
            string(&path),
            pt(full_w),
            pt(full_h)
        );
        if frame.flip_h || frame.flip_v {
            image = format!(
                "scale(x: {}%, y: {}%, origin: center + horizon, reflow: false, {image})",
                if frame.flip_h { -100 } else { 100 },
                if frame.flip_v { -100 } else { 100 }
            );
        }
        let stroke = self.stroke(
            ctx,
            props.iter().rev().find_map(|p| p.child("ln")),
            pic.child("style"),
        );
        let body = format!(
            "#box(width: {}, height: {}, clip: true{})[#place(top + left, dx: {}, dy: {}, {image})]",
            pt(frame.w),
            pt(frame.h),
            stroke.map(|s| format!(", stroke: {s}")).unwrap_or_default(),
            pt(-l * full_w),
            pt(-t * full_h),
        );
        self.place(&frame, &body);
    }

    fn group(&mut self, ctx: Ctx<'a>, group: &'a Element, transform: Transform, master: bool) {
        let Some(xfrm) = group.child("grpSpPr").and_then(|p| p.child("xfrm")) else {
            self.tree(ctx, group, transform, master);
            return;
        };
        let frame = Frame::read(xfrm);
        let child_off = xfrm.child("chOff");
        let child_ext = xfrm.child("chExt");
        let inner = match frame {
            Some(frame) => {
                if frame.rotation.abs() > 0.01 || frame.flip_h || frame.flip_v {
                    self.approximations.insert("rotated-groups");
                }
                let cw = emu(child_ext.and_then(|e| e.attr("cx"))).unwrap_or(frame.w);
                let ch = emu(child_ext.and_then(|e| e.attr("cy"))).unwrap_or(frame.h);
                let sx = if cw > 0.0 { frame.w / cw } else { 1.0 };
                let sy = if ch > 0.0 { frame.h / ch } else { 1.0 };
                let cx = emu(child_off.and_then(|o| o.attr("x"))).unwrap_or(0.0);
                let cy = emu(child_off.and_then(|o| o.attr("y"))).unwrap_or(0.0);
                Transform {
                    dx: frame.x - cx * sx,
                    dy: frame.y - cy * sy,
                    sx,
                    sy,
                }
            }
            None => Transform::IDENTITY,
        };
        self.tree(ctx, group, transform.then(inner), master);
    }

    fn graphic_frame(&mut self, ctx: Ctx<'a>, frame_el: &'a Element, transform: Transform) {
        let inherited = self.inherited(ctx, frame_el);
        let Some(frame) = std::iter::once(frame_el)
            .chain(inherited.iter().rev().copied())
            .find_map(|s| s.child("xfrm").and_then(Frame::read))
        else {
            return;
        };
        let frame = transform.apply(frame);
        let Some(data) = frame_el
            .child("graphic")
            .and_then(|g| g.child("graphicData"))
        else {
            return;
        };
        let uri = data.attr("uri").unwrap_or_default();
        if uri.ends_with("/table") {
            if let Some(table) = data.child("tbl") {
                let body = self.table(ctx, table);
                self.place(&frame, &format!("#place(top + left, {body})"));
            }
        } else if uri.ends_with("/chart") {
            match self.chart(ctx, data, &frame) {
                Ok(body) => self.place(&frame, &format!("#place(top + left, {body})")),
                Err(feature) => {
                    self.unsupported.insert(feature);
                }
            }
        } else if uri.ends_with("/diagram") {
            self.unsupported.insert("diagrams");
        } else if let Some(pic) = descendant(data, "pic") {
            // An embedded object's preview picture, at the frame's place.
            let mut pic = pic.clone();
            if let Some(props) = pic.children.iter_mut().find_map(|n| match n {
                crate::xml::Node::Element(e) if e.name == "spPr" => Some(e),
                _ => None,
            }) {
                props
                    .children
                    .retain(|n| !matches!(n, crate::xml::Node::Element(e) if e.name == "xfrm"));
                let mut xfrm = Element {
                    name: "xfrm".to_string(),
                    ..Element::default()
                };
                let emu_of = |v: f64| format!("{}", (v * 12_700.0).round());
                xfrm.children.push(crate::xml::Node::Element(Element {
                    name: "off".to_string(),
                    attrs: vec![("x".into(), emu_of(frame.x)), ("y".into(), emu_of(frame.y))],
                    children: Vec::new(),
                }));
                xfrm.children.push(crate::xml::Node::Element(Element {
                    name: "ext".to_string(),
                    attrs: vec![
                        ("cx".into(), emu_of(frame.w)),
                        ("cy".into(), emu_of(frame.h)),
                    ],
                    children: Vec::new(),
                }));
                props.children.push(crate::xml::Node::Element(xfrm));
            }
            self.picture(ctx, &pic, Transform::IDENTITY);
        } else {
            self.unsupported.insert("ole-objects");
        }
    }

    /// A slide's, layout's or master's background.
    pub(super) fn background(&mut self, ctx: Ctx<'a>, bg: &Element) -> Fill {
        if let Some(props) = bg.child("bgPr") {
            return match props.elements().find(|e| FILLS.contains(&e.name.as_str())) {
                Some(fill) => self.fill_element(ctx, fill, None),
                None => Fill::None,
            };
        }
        let Some(reference) = bg.child("bgRef") else {
            return Fill::None;
        };
        let colour = self.colour(ctx, reference, None);
        let idx = reference
            .attr("idx")
            .and_then(|i| i.parse::<usize>().ok())
            .unwrap_or(0);
        let design = &ctx.slide.design;
        let theme = match idx {
            1001.. => design.backgrounds.get(idx - 1001),
            1..=999 => design.fills.get(idx - 1),
            _ => None,
        };
        match (theme, colour) {
            (Some(element), _) => self.fill_element(ctx.theme(), element, colour),
            (None, Some(c)) => Fill::Paint(c.markup()),
            (None, None) => Fill::None,
        }
    }
}

pub(super) fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// The first descendant with this local name.
pub(super) fn descendant<'e>(element: &'e Element, name: &str) -> Option<&'e Element> {
    element.elements().find_map(|child| {
        if child.name == name {
            Some(child)
        } else {
            descendant(child, name)
        }
    })
}
