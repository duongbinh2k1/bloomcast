//! Legacy VML drawings (`w:pict`, `w:object`): pictures, horizontal rules,
//! and plain shapes (rectangles, rounded rectangles, ovals, lines, text
//! boxes) written as the DrawingML shape they stand for, so the renderer
//! slides and sheets use draws them. Groups, freeforms and WordArt are
//! reported.

use super::Reader;
use super::media::place;
use crate::drawing::Frame;
use crate::model::{
    Floating, Image, Inline, Paragraph, Placement, Position, PositionFrom, Rule, RuleAlign, Wrap,
    WrapKind, WrapSides,
};
use crate::xml::Element;

/// English Metric Units per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// VML's defaults: a white fill, a black ¾ pt outline, and text inset
/// 0.1" left and right, 0.05" top and bottom.
const DEFAULT_FILL: &str = "FFFFFF";
const DEFAULT_STROKE: &str = "000000";
const DEFAULT_STROKE_WIDTH: f64 = 0.75;
const DEFAULT_INSETS: [f64; 4] = [7.2, 3.6, 7.2, 3.6];
/// Word's horizontal rule colour when it gives none.
const DEFAULT_RULE: &str = "A0A0A0";
/// The shape types (`o:spt`) of a rectangle and a text box.
const RECT_TYPES: [&str; 2] = ["1", "202"];

impl Reader<'_> {
    /// A VML drawing in a run; what this backend cannot draw is reported.
    pub(super) fn vml(&mut self, element: &Element, current: &mut Paragraph) {
        let Some(shape) = element
            .elements()
            .find(|e| e.name != "shapetype" && e.name != "OLEObject")
        else {
            // Nothing drawn: an empty `w:pict`, or a shape type alone.
            return;
        };
        let style = Style::read(shape.attr("style").unwrap_or_default());
        if let Some(data) = shape.child("imagedata") {
            self.vml_picture(shape, data, &style, current);
        } else if shape.attr("hr").is_some_and(truthy) {
            current.inlines.push(Inline::Rule(rule(shape, &style)));
        } else {
            let drawn = drawingml(shape, &style).and_then(|(graphic, frame)| {
                let shape = self.shape(&graphic, &frame)?;
                Some((shape, frame))
            });
            match drawn {
                Some((shape, frame)) => place(current, Floating::Shape(shape), frame),
                None => {
                    self.unsupported.insert("shapes");
                }
            }
        }
    }

    /// A shape filled by a picture, in the line or floating.
    fn vml_picture(
        &mut self,
        shape: &Element,
        data: &Element,
        style: &Style,
        current: &mut Paragraph,
    ) {
        let id = data.attr("id").or_else(|| data.attr("relid"));
        let (Some(id), Some(width), Some(height)) = (id, style.width, style.height) else {
            self.unsupported.insert("shapes");
            return;
        };
        let Some(path) = self.image_file(id) else {
            self.unsupported.insert("images");
            return;
        };
        let image = Image {
            path,
            width,
            height,
            chart: None,
        };
        let frame = style.frame(shape, (0.0, 0.0), (width, height));
        place(current, Floating::Image(image), frame);
    }
}

/// The parts of a VML `style` attribute that size and place a shape.
#[derive(Debug, Default, PartialEq)]
struct Style {
    width: Option<f64>,
    height: Option<f64>,
    /// Positioned out of the line of text (`position:absolute`).
    floating: bool,
    /// `margin-left` and `left` added, `margin-top` and `top`.
    x: f64,
    y: f64,
    /// `mso-position-horizontal`/`-vertical` and their `-relative`.
    h_align: Option<String>,
    v_align: Option<String>,
    h_from: Option<String>,
    v_from: Option<String>,
    rotated: bool,
}

impl Style {
    fn read(style: &str) -> Self {
        let mut read = Self::default();
        for declaration in style.split(';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let text = || Some(value.to_ascii_lowercase());
            match name.trim().to_ascii_lowercase().as_str() {
                "width" => read.width = css_length(value),
                "height" => read.height = css_length(value),
                "position" => read.floating = value.eq_ignore_ascii_case("absolute"),
                "margin-left" | "left" => read.x += css_length_signed(value).unwrap_or(0.0),
                "margin-top" | "top" => read.y += css_length_signed(value).unwrap_or(0.0),
                "mso-position-horizontal" => read.h_align = text(),
                "mso-position-vertical" => read.v_align = text(),
                "mso-position-horizontal-relative" => read.h_from = text(),
                "mso-position-vertical-relative" => read.v_from = text(),
                "rotation" => read.rotated = css_length_signed(value).is_some_and(|r| r != 0.0),
                _ => {}
            }
        }
        read
    }

    /// Where a shape of `size` goes, `offset` from its style's position
    /// (a line's corner): in the line, or anchored as its style says.
    fn frame(&self, shape: &Element, (dx, dy): (f64, f64), (width, height): (f64, f64)) -> Frame {
        let position = |align: &Option<String>, from: &Option<String>, offset: f64| Position {
            from: match from.as_deref() {
                Some("page") => PositionFrom::Page,
                Some("margin") => PositionFrom::Margin,
                _ => PositionFrom::Text,
            },
            place: match align.as_deref() {
                Some("left" | "top" | "inside") => Placement::Start,
                Some("center") => Placement::Center,
                Some("right" | "bottom" | "outside") => Placement::End,
                _ => Placement::Offset(offset),
            },
        };
        Frame {
            width,
            height,
            anchor: self.floating.then(|| {
                (
                    position(&self.h_align, &self.h_from, self.x + dx),
                    position(&self.v_align, &self.v_from, self.y + dy),
                )
            }),
            wrap: self.floating.then(|| wrap(shape)).flatten(),
        }
    }
}

/// `w10:wrap`: text makes way for a floating shape only when it says so.
fn wrap(shape: &Element) -> Option<Wrap> {
    let element = shape.child("wrap")?;
    let kind = match element.attr("type")? {
        "square" | "tight" | "through" => WrapKind::Square,
        "topAndBottom" => WrapKind::TopAndBottom,
        _ => return None,
    };
    Some(Wrap {
        kind,
        sides: WrapSides::read(element.attr("side")),
        top: 0.0,
        bottom: 0.0,
        left: 0.0,
        right: 0.0,
    })
}

/// A horizontal rule: `o:hrpct` tenths of a percent of the line (none, or
/// 0, for all of it), `o:hralign`, the style's height and the fill colour.
fn rule(shape: &Element, style: &Style) -> Rule {
    let share = shape
        .attr("hrpct")
        .and_then(|p| p.parse::<f64>().ok())
        .filter(|p| *p > 0.0 && *p < 1000.0)
        .map_or(1.0, |p| p / 1000.0);
    Rule {
        share,
        height: style.height.unwrap_or(DEFAULT_STROKE_WIDTH),
        color: shape
            .attr("fillcolor")
            .and_then(colour)
            .unwrap_or_else(|| DEFAULT_RULE.to_string()),
        align: match shape.attr("hralign") {
            Some("left") => RuleAlign::Left,
            Some("right") => RuleAlign::Right,
            _ => RuleAlign::Center,
        },
    }
}

/// The DrawingML `a:graphicData` a plain VML shape stands for, and where
/// it goes; `None` for a shape this backend does not translate.
fn drawingml(shape: &Element, style: &Style) -> Option<(Element, Frame)> {
    if style.rotated {
        return None;
    }
    let (geometry, adjust) = match shape.name.as_str() {
        "rect" => ("rect", None),
        "oval" => ("ellipse", None),
        "line" => ("line", None),
        // `arcsize`: the corner radius as a share of the shorter side.
        "roundrect" => ("roundRect", Some(fraction(shape.attr("arcsize"))?)),
        "shape" if is_rect_type(shape) => ("rect", None),
        _ => return None,
    };
    let (offset, size, flips) = if geometry == "line" {
        let from = point(shape.attr("from").unwrap_or("0,0"))?;
        let to = point(shape.attr("to").unwrap_or("10,10"))?;
        (
            (from.0.min(to.0), from.1.min(to.1)),
            ((to.0 - from.0).abs(), (to.1 - from.1).abs()),
            (to.0 < from.0, to.1 < from.1),
        )
    } else {
        ((0.0, 0.0), (style.width?, style.height?), (false, false))
    };
    let mut properties = vec![xfrm(size, flips), preset(geometry, adjust)];
    if geometry != "line" {
        properties.push(if shape.attr("filled").is_some_and(falsy) {
            Element::new("noFill", &[], Vec::new())
        } else {
            solid(shape.attr("fillcolor"), DEFAULT_FILL)
        });
    }
    properties.push(outline(shape));
    let mut children = vec![Element::new("spPr", &[], properties)];
    if let Some(text_box) = shape.child("textbox") {
        children.extend(text(text_box).into_iter().flatten());
    }
    let wsp = Element::new("wsp", &[], children);
    let graphic = Element::new("graphicData", &[], vec![wsp]);
    Some((graphic, style.frame(shape, offset, size)))
}

/// A `v:shape` of the rectangle or text box type.
fn is_rect_type(shape: &Element) -> bool {
    let spt = shape.attr("spt").or_else(|| {
        let reference = shape.attr("type")?;
        reference.rsplit_once("_t").map(|(_, number)| number)
    });
    let has_path = shape.attr("path").is_some() || shape.child("path").is_some();
    spt.is_some_and(|t| RECT_TYPES.contains(&t)) && !has_path
}

/// `a:xfrm` of a shape `size` points large.
fn xfrm((w, h): (f64, f64), (flip_h, flip_v): (bool, bool)) -> Element {
    let emu = |points: f64| ((points * EMU_PER_POINT).round() as i64).to_string();
    let mut attrs = Vec::new();
    if flip_h {
        attrs.push(("flipH", "1".to_string()));
    }
    if flip_v {
        attrs.push(("flipV", "1".to_string()));
    }
    let origin = [("x", "0".to_string()), ("y", "0".to_string())];
    Element::new(
        "xfrm",
        &attrs,
        vec![
            Element::new("off", &origin, Vec::new()),
            Element::new("ext", &[("cx", emu(w)), ("cy", emu(h))], Vec::new()),
        ],
    )
}

/// `a:prstGeom`, with a rounded rectangle's corner as its `adj`.
fn preset(name: &str, adjust: Option<f64>) -> Element {
    let guides = adjust
        .map(|share| {
            let value = format!("val {}", (share * 50_000.0).round() as i64);
            Element::new("gd", &[("name", "adj".into()), ("fmla", value)], Vec::new())
        })
        .into_iter()
        .collect();
    Element::new(
        "prstGeom",
        &[("prst", name.to_string())],
        vec![Element::new("avLst", &[], guides)],
    )
}

/// `a:solidFill` of a VML colour, or of `default` when it names none.
fn solid(value: Option<&str>, default: &str) -> Element {
    let rgb = value
        .and_then(colour)
        .unwrap_or_else(|| default.to_string());
    let colour = Element::new("srgbClr", &[("val", rgb)], Vec::new());
    Element::new("solidFill", &[], vec![colour])
}

/// `a:ln` of a VML shape's `stroked`, `strokecolor` and `strokeweight`.
fn outline(shape: &Element) -> Element {
    if shape.attr("stroked").is_some_and(falsy) {
        return Element::new("ln", &[], vec![Element::new("noFill", &[], Vec::new())]);
    }
    let width = shape
        .attr("strokeweight")
        .and_then(css_length)
        .unwrap_or(DEFAULT_STROKE_WIDTH);
    let emu = ((width * EMU_PER_POINT).round() as i64).to_string();
    Element::new(
        "ln",
        &[("w", emu)],
        vec![solid(shape.attr("strokecolor"), DEFAULT_STROKE)],
    )
}

/// `v:textbox` as a Word shape's `wps:txbx` and `wps:bodyPr` (`inset`:
/// left, top, right, bottom, each defaulting).
fn text(text_box: &Element) -> Option<[Element; 2]> {
    let content = text_box.child("txbxContent")?.clone();
    let mut insets = DEFAULT_INSETS;
    for (side, value) in insets
        .iter_mut()
        .zip(text_box.attr("inset").unwrap_or_default().split(','))
    {
        if let Some(length) = css_length(value.trim()) {
            *side = length;
        }
    }
    let emu = |points: f64| ((points * EMU_PER_POINT).round() as i64).to_string();
    let body = Element::new(
        "bodyPr",
        &[
            ("lIns", emu(insets[0])),
            ("tIns", emu(insets[1])),
            ("rIns", emu(insets[2])),
            ("bIns", emu(insets[3])),
        ],
        Vec::new(),
    );
    Some([Element::new("txbx", &[], vec![content]), body])
}

/// A VML colour as `RRGGBB`: `#rrggbb`, `#rgb` or a basic colour name,
/// before any `[index]` Word adds.
fn colour(value: &str) -> Option<String> {
    let value = value.split_whitespace().next()?.to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        let hex = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            6 => hex.to_string(),
            _ => return None,
        };
        return hex
            .chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| hex.to_ascii_uppercase());
    }
    let rgb = match value.as_str() {
        "black" => "000000",
        "white" => "FFFFFF",
        "gray" | "grey" => "808080",
        "silver" => "C0C0C0",
        "red" => "FF0000",
        "maroon" => "800000",
        "yellow" => "FFFF00",
        "olive" => "808000",
        "lime" => "00FF00",
        "green" => "008000",
        "aqua" => "00FFFF",
        "teal" => "008080",
        "blue" => "0000FF",
        "navy" => "000080",
        "fuchsia" => "FF00FF",
        "purple" => "800080",
        _ => return None,
    };
    Some(rgb.to_string())
}

/// A VML fraction: a number, or `NNNf` in 65536ths.
fn fraction(value: Option<&str>) -> Option<f64> {
    let Some(value) = value else {
        // VML's default corner: a fifth of the shorter side.
        return Some(0.2);
    };
    let share = match value.strip_suffix('f') {
        Some(fixed) => fixed.parse::<f64>().ok()? / 65_536.0,
        None => value.parse::<f64>().ok()?,
    };
    (0.0..=0.5).contains(&share).then_some(share)
}

/// `x,y` of a line's `from` or `to`, in points.
fn point(value: &str) -> Option<(f64, f64)> {
    let (x, y) = value.split_once(',')?;
    Some((css_length_signed(x.trim())?, css_length_signed(y.trim())?))
}

fn truthy(value: &str) -> bool {
    matches!(value, "t" | "true" | "1")
}

fn falsy(value: &str) -> bool {
    matches!(value, "f" | "false" | "0")
}

/// A CSS length in points, not negative.
fn css_length(value: &str) -> Option<f64> {
    css_length_signed(value).filter(|length| *length >= 0.0)
}

/// A CSS length in points (VML writes `pt` mostly; a bare number is pixels).
fn css_length_signed(value: &str) -> Option<f64> {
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
    length.is_finite().then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    fn shape(source: &str) -> Element {
        xml::parse("v.xml", source.as_bytes()).unwrap()
    }

    #[test]
    fn style_gives_size_and_placement() {
        let style = Style::read("width:120pt; height:1in;mso-position-horizontal:center");
        assert_eq!((style.width, style.height), (Some(120.0), Some(72.0)));
        assert!(!style.floating);
        let style = Style::read("position:absolute;margin-left:10pt;left:2pt;width:10pt");
        assert!(style.floating);
        assert_eq!(style.x, 12.0);
        assert_eq!(css_length("40"), Some(30.0));
        assert_eq!(css_length("2.54cm"), Some(72.0));
        assert_eq!(css_length("3em"), None);
        assert_eq!(css_length("-"), None);
        assert_eq!(css_length("-2pt"), None);
    }

    #[test]
    fn rules_take_their_share_colour_and_height() {
        let hr = shape(
            r##"<v:rect xmlns:v="v" xmlns:o="o" style="width:0;height:1.5pt" o:hralign="left" o:hrpct="500" o:hr="t" fillcolor="#aca899 [3204]" stroked="f"/>"##,
        );
        let rule = rule(&hr, &Style::read(hr.attr("style").unwrap()));
        assert_eq!(rule.share, 0.5);
        assert_eq!(rule.height, 1.5);
        assert_eq!(rule.color, "ACA899");
        assert_eq!(rule.align, RuleAlign::Left);
    }

    #[test]
    fn plain_shapes_become_drawingml() {
        let rect = shape(
            r##"<v:roundrect xmlns:v="v" style="position:absolute;margin-left:5pt;margin-top:6pt;width:100pt;height:50pt" arcsize="10923f" fillcolor="red" strokeweight="2pt"><v:textbox inset="0,0,0,0"><w:txbxContent xmlns:w="w"/></v:textbox></v:roundrect>"##,
        );
        let (graphic, frame) = drawingml(&rect, &Style::read(rect.attr("style").unwrap())).unwrap();
        let wsp = graphic.child("wsp").unwrap();
        let properties = wsp.child("spPr").unwrap();
        let geometry = properties.child("prstGeom").unwrap();
        assert_eq!(geometry.attr("prst"), Some("roundRect"));
        let adj = geometry.child("avLst").unwrap().child("gd").unwrap();
        assert_eq!(adj.attr("fmla"), Some("val 8334"));
        let fill = properties
            .child("solidFill")
            .unwrap()
            .child("srgbClr")
            .unwrap();
        assert_eq!(fill.attr("val"), Some("FF0000"));
        assert_eq!(properties.child("ln").unwrap().attr("w"), Some("25400"));
        assert!(wsp.child("txbx").unwrap().child("txbxContent").is_some());
        assert_eq!(wsp.child("bodyPr").unwrap().attr("lIns"), Some("0"));
        assert_eq!((frame.width, frame.height), (100.0, 50.0));
        let (h, v) = frame.anchor.unwrap();
        assert_eq!(
            (h.place, v.place),
            (Placement::Offset(5.0), Placement::Offset(6.0))
        );
        assert!(frame.wrap.is_none());
    }

    #[test]
    fn lines_run_between_their_points() {
        let line = shape(
            r#"<v:line xmlns:v="v" style="position:absolute" from="252pt,146.8pt" to="200pt,146.8pt"/>"#,
        );
        let (graphic, frame) = drawingml(&line, &Style::read(line.attr("style").unwrap())).unwrap();
        let xfrm = graphic
            .child("wsp")
            .unwrap()
            .child("spPr")
            .unwrap()
            .child("xfrm")
            .unwrap();
        assert_eq!(xfrm.attr("flipH"), Some("1"));
        assert_eq!((frame.width, frame.height), (52.0, 0.0));
        let (h, v) = frame.anchor.unwrap();
        assert_eq!(
            (h.place, v.place),
            (Placement::Offset(200.0), Placement::Offset(146.8))
        );
    }

    #[test]
    fn freeforms_and_unknown_colours_are_left_out() {
        let freeform =
            shape(r#"<v:shape xmlns:v="v" style="width:1pt;height:1pt" path="m0,0l1,1e"/>"#);
        assert!(drawingml(&freeform, &Style::default()).is_none());
        assert_eq!(colour("window"), None);
        assert_eq!(colour("#abc"), Some("AABBCC".to_string()));
    }
}
