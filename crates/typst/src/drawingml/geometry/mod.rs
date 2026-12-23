//! Shape geometry (ECMA-376 §20.1.9): the outline of a preset shape
//! (`a:prstGeom`, defined by the standard's `presetShapeDefinitions.xml`)
//! or a custom one (`a:custGeom`), computed for a shape's size and adjust
//! values and written as Typst `curve` elements.
//!
//! Both are read into a [`Definition`]: adjust values and guides (see
//! [`guide`]), and paths whose points name guides or give numbers.

mod guide;
mod path;
mod presets;

use guide::Guides;

use crate::xml::Element;

/// Guides, paths and commands one geometry may hold: a file's custom
/// geometry is untrusted, and each command is markup to lay out.
const MAX_GUIDES: usize = 1_000;
const MAX_COMMANDS: usize = 10_000;

/// A geometry as the standard writes it: formulas and paths over guides.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Definition {
    /// Adjust values and their defaults (`avLst`).
    av: Vec<(String, String)>,
    /// Guides (`gdLst`).
    gd: Vec<(String, String)>,
    /// The text rectangle (`a:rect`): left, top, right and bottom.
    text: Option<[String; 4]>,
    paths: Vec<PathDef>,
}

/// How a path is filled (`a:path/@fill`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FillMode {
    #[default]
    Norm,
    None,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

impl FillMode {
    fn parse(value: &str) -> Self {
        match value {
            "none" => Self::None,
            "lighten" => Self::Lighten,
            "lightenLess" => Self::LightenLess,
            "darken" => Self::Darken,
            "darkenLess" => Self::DarkenLess,
            _ => Self::Norm,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct PathDef {
    /// The path's own coordinate space, when it has one.
    w: Option<f64>,
    h: Option<f64>,
    fill: FillMode,
    stroke: bool,
    commands: Vec<Command>,
}

/// A path command; its arguments name guides or give numbers.
#[derive(Debug, Clone, PartialEq)]
enum Command {
    Move([String; 2]),
    Line([String; 2]),
    /// Radii, start angle and sweep.
    Arc([String; 4]),
    Quad([String; 4]),
    Cubic([String; 6]),
    Close,
}

/// One path of a shape's outline, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outline {
    /// `curve.*` elements, in points from the shape's top-left corner.
    pub elements: Vec<String>,
    pub fill: FillMode,
    pub stroke: bool,
}

impl Definition {
    /// A preset shape by name (`a:prstGeom/@prst`).
    pub(crate) fn preset(name: &str) -> Option<&'static Definition> {
        presets::get(name)
    }

    /// A custom geometry (`a:custGeom`); `None` when it has no path or is
    /// too large to draw.
    pub(crate) fn custom(geometry: &Element) -> Option<Definition> {
        let guides = |name: &str| -> Vec<(String, String)> {
            geometry
                .child(name)
                .map(|list| {
                    list.elements()
                        .filter(|g| g.name == "gd")
                        .filter_map(|g| {
                            Some((g.attr("name")?.to_string(), g.attr("fmla")?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let text = geometry.child("rect").and_then(|rect| {
            let side = |key: &str| rect.attr(key).map(str::to_string);
            Some([side("l")?, side("t")?, side("r")?, side("b")?])
        });
        let definition = Definition {
            av: guides("avLst"),
            gd: guides("gdLst"),
            text,
            paths: geometry
                .child("pathLst")
                .map(|list| {
                    list.elements()
                        .filter(|p| p.name == "path")
                        .map(PathDef::read)
                        .collect()
                })
                .unwrap_or_default(),
        };
        definition.drawable().then_some(definition)
    }

    /// Whether it has something to draw and stays within the limits.
    fn drawable(&self) -> bool {
        let commands: usize = self.paths.iter().map(|p| p.commands.len()).sum();
        commands > 0 && commands <= MAX_COMMANDS && self.av.len() + self.gd.len() <= MAX_GUIDES
    }

    /// The outline of a `w` × `h` points shape whose own adjust values
    /// (`a:avLst` of its `prstGeom`) are `adjust`.
    pub(crate) fn outlines(&self, w: f64, h: f64, adjust: &[(String, String)]) -> Vec<Outline> {
        let guides = self.guides(w, h, adjust);
        self.paths
            .iter()
            .map(|p| Outline {
                elements: path::elements(p, &guides, w, h),
                fill: p.fill,
                stroke: p.stroke,
            })
            .filter(|o| !o.elements.is_empty())
            .collect()
    }

    /// Where the text of a `w` × `h` points shape goes: its left, top,
    /// right and bottom in points; `None` when the geometry gives no text
    /// rectangle (the text takes the whole frame).
    pub(crate) fn text_rect(
        &self,
        w: f64,
        h: f64,
        adjust: &[(String, String)],
    ) -> Option<[f64; 4]> {
        let text = self.text.as_ref()?;
        let guides = self.guides(w, h, adjust);
        let [l, t, r, b] = text.each_ref().map(|side| guides.arg(side));
        (r > l && b > t).then_some([l, t, r, b])
    }

    /// The guides of a `w` × `h` points shape: its own adjust values
    /// (`a:avLst` of its `prstGeom`) in place of the defaults, then the
    /// geometry's guides.
    fn guides(&self, w: f64, h: f64, adjust: &[(String, String)]) -> Guides {
        let mut guides = Guides::new(w, h);
        // The shape's own adjust values replace the defaults.
        for (name, formula) in adjust {
            if self.av.iter().any(|(n, _)| n == name) {
                guides.define(name, formula);
            }
        }
        for (name, formula) in &self.av {
            if !guides.has(name) {
                guides.define(name, formula);
            }
        }
        for (name, formula) in &self.gd {
            guides.define(name, formula);
        }
        guides
    }
}

impl PathDef {
    fn read(path: &Element) -> Self {
        let number = |key: &str| {
            path.attr(key)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| *v > 0.0)
        };
        let point = |e: &Element| -> Option<[String; 2]> {
            let pt = e.child("pt")?;
            Some([pt.attr("x")?.to_string(), pt.attr("y")?.to_string()])
        };
        let points = |e: &Element| -> Vec<String> {
            e.elements()
                .filter(|p| p.name == "pt")
                .flat_map(|p| [p.attr("x").unwrap_or("0"), p.attr("y").unwrap_or("0")])
                .map(str::to_string)
                .collect()
        };
        let commands = path
            .elements()
            .filter_map(|c| match c.name.as_str() {
                "moveTo" => point(c).map(Command::Move),
                "lnTo" => point(c).map(Command::Line),
                "arcTo" => {
                    let arg = |k: &str| c.attr(k).unwrap_or("0").to_string();
                    Some(Command::Arc([
                        arg("wR"),
                        arg("hR"),
                        arg("stAng"),
                        arg("swAng"),
                    ]))
                }
                "quadBezTo" => points(c).try_into().ok().map(Command::Quad),
                "cubicBezTo" => points(c).try_into().ok().map(Command::Cubic),
                "close" => Some(Command::Close),
                _ => None,
            })
            .take(MAX_COMMANDS + 1)
            .collect();
        PathDef {
            w: number("w"),
            h: number("h"),
            fill: FillMode::parse(path.attr("fill").unwrap_or_default()),
            stroke: path.attr("stroke").is_none_or(|v| v != "0" && v != "false"),
            commands,
        }
    }

    /// A path from its compact form (see `data/compact_presets.py`).
    fn compact(text: &str) -> Option<Self> {
        let mut parts = text.split('|');
        let attrs: Vec<&str> = parts.next()?.split(',').collect();
        let number = |i: usize| {
            attrs
                .get(i)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| *v > 0.0)
        };
        let commands = parts
            .map(|c| {
                let mut words = c.split(' ');
                let op = words.next()?;
                let args: Vec<String> = words.map(str::to_string).collect();
                Some(match op {
                    "M" => Command::Move(args.try_into().ok()?),
                    "L" => Command::Line(args.try_into().ok()?),
                    "A" => Command::Arc(args.try_into().ok()?),
                    "Q" => Command::Quad(args.try_into().ok()?),
                    "C" => Command::Cubic(args.try_into().ok()?),
                    "Z" => Command::Close,
                    _ => return None,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(PathDef {
            w: number(0),
            h: number(1),
            fill: FillMode::parse(attrs.get(2).copied().unwrap_or_default()),
            stroke: attrs.get(3).is_none_or(|v| *v != "0" && *v != "false"),
            commands,
        })
    }
}

/// `name=formula` pairs joined by `;`.
fn compact_guides(text: &str) -> Vec<(String, String)> {
    text.split(';')
        .filter_map(|g| g.split_once('='))
        .map(|(n, f)| (n.to_string(), f.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_right_arrow_follows_its_adjust_values() {
        let arrow = Definition::preset("rightArrow").unwrap();
        let outline = &arrow.outlines(200.0, 100.0, &[])[0];
        // Shaft half as tall as the shape, head as long as it is tall
        // (adj1 = adj2 = 50%, ss = 100).
        assert_eq!(
            outline.elements,
            [
                "curve.move((0pt, 25pt))",
                "curve.line((150pt, 25pt))",
                "curve.line((150pt, 0pt))",
                "curve.line((200pt, 50pt))",
                "curve.line((150pt, 100pt))",
                "curve.line((150pt, 75pt))",
                "curve.line((0pt, 75pt))",
                "curve.close(mode: \"straight\")",
            ]
        );
        let thin = arrow.outlines(200.0, 100.0, &[("adj1".into(), "val 20000".into())]);
        assert!(
            thin[0].elements[0].ends_with("40pt))"),
            "{:?}",
            thin[0].elements
        );
    }

    #[test]
    fn every_preset_of_the_standard_is_drawn() {
        let names = presets::names();
        assert_eq!(names.len(), 187);
        for name in names {
            let outlines = Definition::preset(name).unwrap().outlines(120.0, 80.0, &[]);
            assert!(!outlines.is_empty(), "{name}");
            for o in &outlines {
                for e in &o.elements {
                    assert!(!e.contains("NaN") && !e.contains("inf"), "{name}: {e}");
                }
            }
        }
    }

    #[test]
    fn custom_geometry_is_read_with_its_coordinate_space() {
        let xml = br#"<custGeom><avLst/><gdLst><gd name="m" fmla="*/ w 1 2"/></gdLst><pathLst>
            <path w="100" h="100"><moveTo><pt x="0" y="0"/></moveTo><lnTo><pt x="100" y="100"/></lnTo></path>
            <path fill="none" stroke="0"><moveTo><pt x="m" y="0"/></moveTo><lnTo><pt x="m" y="h"/></lnTo></path>
            </pathLst></custGeom>"#;
        let element = crate::xml::parse("test", xml).unwrap();
        let geometry = Definition::custom(&element).unwrap();
        let outlines = geometry.outlines(40.0, 20.0, &[]);
        assert_eq!(outlines[0].elements[1], "curve.line((40pt, 20pt))");
        assert_eq!(outlines[1].elements[0], "curve.move((20pt, 0pt))");
        assert_eq!(
            (outlines[1].fill, outlines[1].stroke),
            (FillMode::None, false)
        );
        let empty = crate::xml::parse("test", b"<custGeom><pathLst/></custGeom>").unwrap();
        assert!(Definition::custom(&empty).is_none());
    }
}
