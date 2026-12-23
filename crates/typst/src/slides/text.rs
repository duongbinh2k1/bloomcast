//! Text bodies: paragraphs with the level styles they inherit (master text
//! styles, then the master's, layout's and shape's list styles), bullets
//! and automatic numbers, runs with their fonts and colours, line and
//! paragraph spacing, insets, vertical anchoring, columns and autofit.

use std::fmt::Write;

use super::emu;
use super::render::{Ctx, Render};
use crate::drawingml::Paint;
use crate::markup::{family, pt, text_with_line_breaks};
use crate::numbering;
use crate::xml::Element;

/// The styles a text body takes after, lowest priority first.
pub(super) struct TextStyle<'a> {
    /// List styles (`lstStyle`, `titleStyle`…), each with `lvlNpPr`.
    pub lists: Vec<&'a Element>,
    /// Body properties of the master's and layout's placeholders, then
    /// the shape's own.
    pub bodies: Vec<&'a Element>,
    /// The font and colour of the shape's style (`fontRef`).
    pub font: Option<String>,
    pub colour: Option<Paint>,
    /// Whether `lists[0]` is the master's (or presentation's) base style,
    /// which the shape style's font and colour override.
    pub base: bool,
    /// Bold or italic from a table style.
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}

/// A run's resolved properties.
#[derive(Debug, Clone)]
struct Props {
    family: String,
    size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    baseline: f64,
    caps: Caps,
    spacing: f64,
    paint: Option<Paint>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Caps {
    None,
    All,
    Small,
}

/// The last element of `chain` with this attribute wins.
fn attr<'e>(chain: &[&'e Element], key: &str) -> Option<&'e str> {
    chain.iter().rev().find_map(|e| e.attr(key))
}

fn child<'e>(chain: &[&'e Element], name: &str) -> Option<&'e Element> {
    chain.iter().rev().find_map(|e| e.child(name))
}

/// The last element with any child named in `names`: that child.
fn group<'e>(chain: &[&'e Element], names: &[&str]) -> Option<&'e Element> {
    chain
        .iter()
        .rev()
        .find_map(|e| e.elements().find(|c| names.contains(&c.name.as_str())))
}

fn on(value: Option<&str>) -> Option<bool> {
    value.map(|v| matches!(v, "1" | "true" | "on"))
}

/// Default insets: 0.1" at the sides, 0.05" above and below.
const INSET_X: f64 = 7.2;
const INSET_Y: f64 = 3.6;

impl<'a> Render<'a> {
    /// A text body laid out in a `w` × `h` box at its top-left; `None`
    /// when it holds no text.
    pub fn text_body(
        &mut self,
        ctx: Ctx<'a>,
        tx: &Element,
        style: &TextStyle<'_>,
        w: f64,
        h: f64,
    ) -> Option<String> {
        let mut bodies = style.bodies.clone();
        if let Some(own) = tx.child("bodyPr") {
            bodies.push(own);
        }
        let paragraphs: Vec<&Element> = tx.elements().filter(|e| e.name == "p").collect();
        if !paragraphs.iter().any(|p| has_text(p)) {
            return None;
        }
        let wrap = attr(&bodies, "wrap") != Some("none");
        let autofit = bodies
            .last()
            .and_then(|b| b.child("normAutofit"))
            .map(|a| {
                let pct = |k: &str| {
                    a.attr(k)
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v / 100_000.0)
                };
                (
                    pct("fontScale").unwrap_or(1.0),
                    pct("lnSpcReduction").unwrap_or(0.0),
                )
            })
            .unwrap_or((1.0, 0.0));
        let content = self.paragraphs(ctx, &paragraphs, style, autofit, wrap);
        Some(self.text_frame(&bodies, &content, w, h))
    }

    /// `content` in a `w` × `h` frame laid out as the text body properties
    /// `bodies` (the last one winning) say: insets, columns and where the
    /// text sits.
    pub fn text_frame(&mut self, bodies: &[&Element], content: &str, w: f64, h: f64) -> String {
        if attr(bodies, "vert").is_some_and(|v| v != "horz") {
            self.unsupported.insert("vertical-text");
        }
        let inset = |key: &str, default: f64| emu(attr(bodies, key)).unwrap_or(default);
        let (left, right) = (inset("lIns", INSET_X), inset("rIns", INSET_X));
        let (top, bottom) = (inset("tIns", INSET_Y), inset("bIns", INSET_Y));
        let columns = attr(bodies, "numCol")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1);
        let content = if columns > 1 {
            format!(
                "#columns({columns}, gutter: {})[{content}]",
                pt(emu(attr(bodies, "spcCol")).unwrap_or(0.0))
            )
        } else {
            content.to_string()
        };
        let anchor = match attr(bodies, "anchor") {
            Some("ctr") => "horizon",
            Some("b") => "bottom",
            _ => "top",
        };
        format!(
            "block(width: {}, height: {}, inset: (left: {}, right: {}, top: {}, bottom: {}), breakable: false)[#align({anchor})[#block(width: 100%)[{content}]]]",
            pt(w),
            pt(h),
            pt(left),
            pt(right),
            pt(top),
            pt(bottom)
        )
    }

    /// Paragraphs in sequence, as flowing content (also for table cells).
    pub fn paragraphs(
        &mut self,
        ctx: Ctx<'a>,
        paragraphs: &[&Element],
        style: &TextStyle<'_>,
        (scale, reduction): (f64, f64),
        wrap: bool,
    ) -> String {
        let mut out = String::new();
        // Automatic numbers per level, `None` once interrupted.
        let mut counters: [Option<i64>; 9] = [None; 9];
        for (index, p) in paragraphs.iter().enumerate() {
            let own = p.child("pPr");
            let level = own
                .and_then(|p| p.attr("lvl"))
                .and_then(|l| l.parse::<usize>().ok())
                .unwrap_or(0)
                .min(8);
            let level_name = format!("lvl{}pPr", level + 1);
            let mut chain: Vec<&Element> = style
                .lists
                .iter()
                .filter_map(|l| l.child(&level_name))
                .collect();
            chain.extend(own);
            for deeper in counters.iter_mut().skip(level + 1) {
                *deeper = None;
            }
            let runs_chain: Vec<&Element> =
                chain.iter().filter_map(|c| c.child("defRPr")).collect();
            // Run defaults of the base style rank below the shape style.
            let base = usize::from(
                style.base
                    && style
                        .lists
                        .first()
                        .and_then(|l| l.child(&level_name))
                        .and_then(|p| p.child("defRPr"))
                        .is_some(),
            );
            let first_props = p
                .elements()
                .find(|e| matches!(e.name.as_str(), "r" | "fld"))
                .and_then(|r| r.child("rPr"))
                .or_else(|| p.child("endParaRPr"));
            let mut first_chain = runs_chain.clone();
            first_chain.extend(first_props);
            let first = self.props(ctx, &first_chain, base, style, scale);

            // Bullet or number.
            let bullet_kind = group(&chain, &["buNone", "buChar", "buAutoNum", "buBlip"]);
            let empty = !has_text(p);
            let label = match bullet_kind {
                Some(b) if b.name == "buChar" && !empty => b.attr("char").map(str::to_string),
                Some(b) if b.name == "buAutoNum" && !empty => {
                    let start = b
                        .attr("startAt")
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(1);
                    let n = counters[level].map_or(start, |n| n + 1);
                    counters[level] = Some(n);
                    Some(autonumber(b.attr("type").unwrap_or("arabicPeriod"), n))
                }
                Some(b) if b.name == "buBlip" => {
                    self.approximations.insert("picture-bullets");
                    Some("•".to_string())
                }
                _ => {
                    if !empty {
                        counters[level] = None;
                    }
                    None
                }
            };
            let label = label.map(|text| self.bullet(ctx, &chain, &first, &text, bullet_kind));

            let margin = emu(attr(&chain, "marL")).unwrap_or(0.0);
            let indent = emu(attr(&chain, "indent")).unwrap_or(0.0);
            let align = match attr(&chain, "algn") {
                Some("ctr") => "center",
                Some("r") => "right",
                Some("just" | "dist" | "justLow" | "thaiDist") => "justify",
                _ => "left",
            };
            let (above, below) = self.line_box(&chain, &first, reduction);
            let before = if index == 0 {
                0.0
            } else {
                spacing(child(&chain, "spcBef"), &first)
            };
            let after = spacing(child(&chain, "spcAft"), &first);
            let (pad, hanging, first_line) = if indent < 0.0 {
                ((margin + indent).max(0.0), -indent, 0.0)
            } else {
                (margin, 0.0, indent)
            };
            let mut body = String::new();
            if let Some(label) = &label {
                if hanging > 0.0 {
                    let _ = write!(body, "#box(width: {})[{label}]", pt(hanging));
                } else {
                    let _ = write!(body, "{label}#h(0.3em)");
                }
            }
            let mut runs = self.runs(ctx, p, &runs_chain, base, style, scale, wrap);
            if runs.is_empty() {
                // An empty paragraph still takes a line of its size.
                runs = format!(
                    "#text(font: \"{}\", size: {})[{}]",
                    first.family,
                    pt(first.size),
                    text_with_line_breaks("\u{200B}")
                );
            }
            body.push_str(&runs);
            if before > 0.0 {
                let _ = write!(out, "#v({})", pt(before));
            }
            let _ = write!(
                out,
                "#block(width: 100%)[#pad(left: {})[#set text(top-edge: {}, bottom-edge: -{}); #set par(leading: 0pt, justify: {}, first-line-indent: (amount: {}, all: true), hanging-indent: {}); #set align({}); #par[{body}]]]",
                pt(pad),
                pt(above),
                pt(below),
                align == "justify",
                pt(first_line),
                pt(hanging),
                if align == "justify" { "left" } else { align },
            );
            if after > 0.0 {
                let _ = write!(out, "#v({})", pt(after));
            }
            out.push('\n');
        }
        out
    }

    /// (above, below) the baseline of each line, in points, for the
    /// paragraph's line spacing at its first run's size.
    fn line_box(&self, chain: &[&Element], first: &Props, reduction: f64) -> (f64, f64) {
        let metrics = self.fonts.line_metrics(&first.family);
        let natural = metrics.single() * first.size;
        let descent = metrics.descent * first.size;
        let above = natural - descent;
        let spacing = child(chain, "lnSpc");
        if let Some(points) = spacing
            .and_then(|s| s.child("spcPts"))
            .and_then(|p| p.attr("val"))
            .and_then(|v| v.parse::<f64>().ok())
        {
            let line = points / 100.0;
            return ((line - descent).max(0.0), descent);
        }
        let factor = spacing
            .and_then(|s| s.child("spcPct"))
            .and_then(|p| p.attr("val"))
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(1.0, |v| v / 100_000.0)
            - reduction;
        let factor = factor.max(0.1);
        if factor < 1.0 {
            (above * factor, descent * factor)
        } else {
            // PowerPoint adds the extra space above each line.
            (natural * factor - descent, descent)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn runs(
        &mut self,
        ctx: Ctx<'a>,
        p: &Element,
        defaults: &[&Element],
        base: usize,
        style: &TextStyle<'_>,
        scale: f64,
        wrap: bool,
    ) -> String {
        let mut out = String::new();
        for element in p.elements() {
            let text = match element.name.as_str() {
                "r" => element.child("t").map(Element::text).unwrap_or_default(),
                "fld" => match element.attr("type") {
                    Some("slidenum") => ctx.slide.number.to_string(),
                    _ => {
                        if element
                            .attr("type")
                            .is_some_and(|t| t.starts_with("datetime"))
                        {
                            self.approximations.insert("date-fields");
                        }
                        element.child("t").map(Element::text).unwrap_or_default()
                    }
                },
                "br" => {
                    out.push_str("#linebreak()");
                    continue;
                }
                _ => continue,
            };
            if text.is_empty() {
                continue;
            }
            let own = element.child("rPr");
            let mut chain = defaults.to_vec();
            chain.extend(own);
            let link = own.is_some_and(|r| r.child("hlinkClick").is_some());
            let mut props = self.props(ctx, &chain, base, style, scale);
            if link && !own.is_some_and(|r| r.child("solidFill").is_some()) {
                props.paint = ctx
                    .slide
                    .design
                    .palette
                    .theme
                    .named("hlink")
                    .map(Paint::solid);
                props.underline = true;
            }
            if text.contains('\t') {
                self.approximations.insert("tabs");
            }
            let text = text.replace('\t', "    ");
            let text = match props.caps {
                Caps::All => text.to_uppercase(),
                _ => text,
            };
            let text = if wrap {
                text
            } else {
                text.replace(' ', "\u{a0}")
            };
            out.push_str(&run_markup(&text_with_line_breaks(&text), &props));
        }
        out
    }

    /// A run's properties from its chain of `defRPr`/`rPr`.
    fn props(
        &mut self,
        ctx: Ctx<'a>,
        chain: &[&Element],
        base: usize,
        style: &TextStyle<'_>,
        scale: f64,
    ) -> Props {
        let design = &ctx.slide.design;
        // The shape style's font and colour sit between the base style
        // (`chain[..base]`) and the rest.
        let (below, above) = chain.split_at(base.min(chain.len()));
        let face = |part: &[&Element]| {
            child(part, "latin")
                .and_then(|l| l.attr("typeface"))
                .filter(|t| !t.is_empty())
                .map(|t| match t {
                    "+mj-lt" => design.major.clone(),
                    "+mn-lt" => design.minor.clone(),
                    name => Some(name.to_string()),
                })
        };
        let name = face(above)
            .or_else(|| style.font.clone().map(Some))
            .or_else(|| face(below))
            .flatten()
            .or_else(|| design.minor.clone());
        let family = self.family(name.as_deref());
        let size = attr(chain, "sz")
            .and_then(|s| s.parse::<f64>().ok())
            .map_or(self.text_size, |s| s / 100.0)
            * scale;
        let fills = ["solidFill", "noFill", "gradFill"];
        let fill = group(above, &fills).or_else(|| {
            if style.colour.is_some() {
                None
            } else {
                group(below, &fills)
            }
        });
        let paint = match fill {
            Some(f) if f.name == "noFill" => Some(Paint {
                rgb: crate::drawingml::Rgb::BLACK,
                alpha: 0.0,
            }),
            Some(f) if f.name == "gradFill" => {
                self.approximations.insert("gradient-text");
                f.child("gsLst")
                    .and_then(|l| l.elements().next())
                    .and_then(|gs| self.colour(ctx, gs, None))
            }
            Some(f) => self.colour(ctx, f, None),
            None => style.colour,
        }
        .or_else(|| ctx.palette_for_text());
        Props {
            family,
            size,
            bold: on(attr(chain, "b")).or(style.bold).unwrap_or(false),
            italic: on(attr(chain, "i")).or(style.italic).unwrap_or(false),
            underline: attr(chain, "u").is_some_and(|u| u != "none"),
            strike: attr(chain, "strike").is_some_and(|s| s != "noStrike"),
            baseline: attr(chain, "baseline")
                .and_then(|b| b.parse::<f64>().ok())
                .map_or(0.0, |b| b / 1000.0),
            caps: match attr(chain, "cap") {
                Some("all") => Caps::All,
                Some("small") => Caps::Small,
                _ => Caps::None,
            },
            spacing: attr(chain, "spc")
                .and_then(|s| s.parse::<f64>().ok())
                .map_or(0.0, |s| s / 100.0),
            paint,
        }
    }

    /// A bullet or number in its font, size and colour.
    fn bullet(
        &mut self,
        ctx: Ctx<'a>,
        chain: &[&Element],
        first: &Props,
        text: &str,
        kind: Option<&Element>,
    ) -> String {
        let font = child(chain, "buFont")
            .and_then(|f| f.attr("typeface"))
            .filter(|_| group(chain, &["buFont", "buFontTx"]).is_some_and(|g| g.name == "buFont"));
        let numbered = kind.is_some_and(|k| k.name == "buAutoNum");
        let (text, family) = if !numbered && numbering::is_symbol_font(font) {
            (numbering::bullet(text, font), first.family.clone())
        } else {
            let family = match font {
                Some(f) if !numbered => self.family(Some(f)),
                _ => first.family.clone(),
            };
            (text.to_string(), family)
        };
        let size = match group(chain, &["buSzPct", "buSzPts", "buSzTx"]) {
            Some(s) if s.name == "buSzPct" => {
                first.size
                    * s.attr("val")
                        .and_then(|v| v.parse::<f64>().ok())
                        .map_or(1.0, |v| v / 100_000.0)
            }
            Some(s) if s.name == "buSzPts" => s
                .attr("val")
                .and_then(|v| v.parse::<f64>().ok())
                .map_or(first.size, |v| v / 100.0),
            _ => first.size,
        };
        let paint = match group(chain, &["buClr", "buClrTx"]) {
            Some(c) if c.name == "buClr" => self.colour(ctx, c, None),
            _ => None,
        }
        .or(first.paint);
        let props = Props {
            family,
            size,
            bold: first.bold && numbered,
            italic: first.italic && numbered,
            underline: false,
            strike: false,
            baseline: 0.0,
            caps: Caps::None,
            spacing: 0.0,
            paint,
        };
        run_markup(&text_with_line_breaks(&text), &props)
    }
}

impl Ctx<'_> {
    /// Text without a colour of its own: the slide's `tx1`.
    fn palette_for_text(&self) -> Option<Paint> {
        crate::drawingml::colour::of(
            &Element {
                name: "solidFill".to_string(),
                attrs: Vec::new(),
                children: vec![crate::xml::Node::Element(Element {
                    name: "schemeClr".to_string(),
                    attrs: vec![("val".to_string(), "tx1".to_string())],
                    children: Vec::new(),
                })],
            },
            self.palette,
            None,
        )
    }
}

fn run_markup(text: &str, props: &Props) -> String {
    let mut piece = format!(
        "#text(font: {}, size: {}{}{}{}{})[{text}]",
        family(&props.family),
        pt(props.size),
        if props.bold { ", weight: \"bold\"" } else { "" },
        if props.italic {
            ", style: \"italic\""
        } else {
            ""
        },
        props
            .paint
            .map(|p| format!(", fill: {}", p.markup()))
            .unwrap_or_default(),
        if props.spacing.abs() > 0.01 {
            format!(", tracking: {}", pt(props.spacing))
        } else {
            String::new()
        },
    );
    if props.caps == Caps::Small {
        piece = format!("#smallcaps[{piece}]");
    }
    if props.underline {
        piece = format!("#underline[{piece}]");
    }
    if props.strike {
        piece = format!("#strike[{piece}]");
    }
    if props.baseline > 0.0 {
        piece = format!("#super[{piece}]");
    } else if props.baseline < 0.0 {
        piece = format!("#sub[{piece}]");
    }
    piece
}

/// Space before or after a paragraph: points, or a share of the line.
fn spacing(element: Option<&Element>, first: &Props) -> f64 {
    let Some(element) = element else {
        return 0.0;
    };
    if let Some(v) = element
        .child("spcPts")
        .and_then(|p| p.attr("val"))
        .and_then(|v| v.parse::<f64>().ok())
    {
        return v / 100.0;
    }
    element
        .child("spcPct")
        .and_then(|p| p.attr("val"))
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0.0, |v| v / 100_000.0 * first.size * 1.2)
}

fn has_text(p: &Element) -> bool {
    p.elements().any(|e| {
        matches!(e.name.as_str(), "r" | "fld") && e.child("t").is_some_and(|t| !t.text().is_empty())
    })
}

/// An automatic number in PowerPoint's scheme (`arabicPeriod`,
/// `alphaLcParenR`, `romanUcPeriod`…).
fn autonumber(scheme: &str, n: i64) -> String {
    let (style, suffix) = ["ParenBoth", "ParenR", "Period", "Plain"]
        .iter()
        .find_map(|s| scheme.strip_suffix(s).map(|style| (style, *s)))
        .unwrap_or((scheme, "Period"));
    let value = match style {
        "alphaLc" => numbering::letters(n),
        "alphaUc" => numbering::letters(n).to_uppercase(),
        "romanLc" => numbering::roman(n).to_lowercase(),
        "romanUc" => numbering::roman(n),
        _ => n.to_string(),
    };
    match suffix {
        "ParenBoth" => format!("({value})"),
        "ParenR" => format!("{value})"),
        "Plain" => value,
        _ => format!("{value}."),
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::truthy;
    use super::*;

    #[test]
    fn automatic_numbers() {
        assert_eq!(autonumber("arabicPeriod", 3), "3.");
        assert_eq!(autonumber("alphaLcParenR", 2), "b)");
        assert_eq!(autonumber("romanUcPeriod", 4), "IV.");
        assert_eq!(autonumber("arabicParenBoth", 1), "(1)");
        assert_eq!(autonumber("arabicPlain", 7), "7");
    }

    #[test]
    fn last_style_wins() {
        let a = Element {
            name: "a".into(),
            attrs: vec![("sz".into(), "1800".into())],
            children: Vec::new(),
        };
        let b = Element {
            name: "b".into(),
            attrs: vec![("sz".into(), "2400".into())],
            children: Vec::new(),
        };
        assert_eq!(attr(&[&a, &b], "sz"), Some("2400"));
        assert_eq!(attr(&[&a], "b"), None);
        assert!(truthy(Some("1")));
    }
}
