//! DrawingML colours: `srgbClr`, `schemeClr` through the master's colour
//! map, `sysClr`, `prstClr`, `scrgbClr`, `hslClr`, with the modifiers
//! PowerPoint writes (`lumMod`, `lumOff`, `tint`, `shade`, `satMod`,
//! `alpha`).

use std::collections::HashMap;

use crate::sheet::style::{Rgb, Theme, from_hsl, hex_rgb, hsl};
use crate::xml::Element;

/// A colour with its opacity (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    pub rgb: Rgb,
    pub alpha: f64,
}

impl Paint {
    pub fn solid(rgb: Rgb) -> Self {
        Self { rgb, alpha: 1.0 }
    }

    /// Typst `rgb(...)`, with its alpha when not opaque.
    pub fn markup(self) -> String {
        if self.alpha >= 0.999 {
            format!("rgb(\"{}\")", self.rgb.hex())
        } else {
            let a = (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("rgb(\"{}{a:02x}\")", self.rgb.hex())
        }
    }

    pub fn invisible(self) -> bool {
        self.alpha <= 0.001
    }
}

/// The theme and the colour map (`bg1` → `lt1`…) a part's colours use.
#[derive(Debug, Clone)]
pub struct Palette {
    pub theme: Theme,
    pub map: HashMap<String, String>,
}

impl Palette {
    pub fn new(theme: Theme, map: Option<&Element>) -> Self {
        let mut out: HashMap<String, String> = [
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
        if let Some(map) = map {
            for (key, value) in &map.attrs {
                out.insert(key.clone(), value.clone());
            }
        }
        Self { theme, map: out }
    }

    /// The same theme with a slide's `a:overrideClrMapping`.
    pub fn with_override(&self, map: Option<&Element>) -> Self {
        match map {
            Some(map) => Self::new(self.theme.clone(), Some(map)),
            None => self.clone(),
        }
    }

    fn scheme(&self, name: &str) -> Option<Rgb> {
        let slot = self.map.get(name).map_or(name, String::as_str);
        self.theme.named(slot)
    }
}

/// The colour of a fill-like element (`solidFill`, `buClr`, a gradient
/// stop…): its first colour child.
pub fn of(container: &Element, palette: &Palette, placeholder: Option<Paint>) -> Option<Paint> {
    container
        .elements()
        .find_map(|e| colour(e, palette, placeholder))
}

/// One colour element; `phClr` takes the colour of the style reference
/// that uses it.
pub fn colour(element: &Element, palette: &Palette, placeholder: Option<Paint>) -> Option<Paint> {
    let base = match element.name.as_str() {
        "srgbClr" => Paint::solid(hex_rgb(element.attr("val")?)?),
        "schemeClr" => match element.attr("val")? {
            "phClr" => placeholder?,
            name => Paint::solid(palette.scheme(name)?),
        },
        "sysClr" => Paint::solid(
            element
                .attr("lastClr")
                .and_then(hex_rgb)
                .or_else(|| system(element.attr("val")?))?,
        ),
        "prstClr" => Paint::solid(preset(element.attr("val")?)?),
        "scrgbClr" => {
            let part = |key: &str| {
                let linear = percent(element.attr(key)).unwrap_or(0.0);
                to_byte(gamma(linear))
            };
            Paint::solid(Rgb(part("r"), part("g"), part("b")))
        }
        "hslClr" => {
            let h = element
                .attr("hue")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
                / 21_600_000.0;
            let s = percent(element.attr("sat")).unwrap_or(0.0);
            let l = percent(element.attr("lum")).unwrap_or(0.0);
            Paint::solid(from_hsl(h, s, l))
        }
        _ => return None,
    };
    Some(modify(base, element))
}

fn percent(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().map(|v| v / 100_000.0)
}

fn to_byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Linear light → sRGB.
fn gamma(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB → linear light.
fn linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The modifiers, in document order, as PowerPoint applies them.
fn modify(mut paint: Paint, element: &Element) -> Paint {
    for m in element.elements() {
        let Some(v) = percent(m.attr("val")) else {
            continue;
        };
        match m.name.as_str() {
            "alpha" => paint.alpha = v.clamp(0.0, 1.0),
            "alphaMod" => paint.alpha = (paint.alpha * v).clamp(0.0, 1.0),
            "lumMod" | "lumOff" | "satMod" | "satOff" => {
                let (h, mut s, mut l) = hsl(paint.rgb);
                match m.name.as_str() {
                    "lumMod" => l *= v,
                    "lumOff" => l += v,
                    "satMod" => s *= v,
                    _ => s += v,
                }
                paint.rgb = from_hsl(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
            }
            // Tint and shade work in linear light, toward white or black.
            "tint" | "shade" => {
                let Rgb(r, g, b) = paint.rgb;
                let channel = |c: u8| {
                    let lin = linear(f64::from(c) / 255.0);
                    let lin = if m.name == "tint" {
                        lin * v + (1.0 - v)
                    } else {
                        lin * v
                    };
                    to_byte(gamma(lin))
                };
                paint.rgb = Rgb(channel(r), channel(g), channel(b));
            }
            _ => {}
        }
    }
    paint
}

fn system(name: &str) -> Option<Rgb> {
    Some(match name {
        "windowText" | "btnText" | "menuText" | "captionText" => Rgb(0, 0, 0),
        "window" | "btnHighlight" | "menu" | "highlightText" => Rgb(0xFF, 0xFF, 0xFF),
        "btnFace" | "3dLight" => Rgb(0xF0, 0xF0, 0xF0),
        "grayText" | "btnShadow" => Rgb(0x80, 0x80, 0x80),
        "highlight" => Rgb(0x00, 0x78, 0xD7),
        _ => return None,
    })
}

fn preset(name: &str) -> Option<Rgb> {
    let n: u32 = match name {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "lime" => 0x00FF00,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "cyan" | "aqua" => 0x00FFFF,
        "magenta" | "fuchsia" => 0xFF00FF,
        "gray" | "grey" => 0x808080,
        "silver" => 0xC0C0C0,
        "maroon" => 0x800000,
        "navy" => 0x000080,
        "olive" => 0x808000,
        "purple" => 0x800080,
        "teal" => 0x008080,
        "orange" => 0xFFA500,
        "darkGray" | "dkGray" => 0xA9A9A9,
        "lightGray" | "ltGray" => 0xD3D3D3,
        _ => return None,
    };
    Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    fn paint(xml_text: &str) -> Paint {
        let e = xml::parse("t", xml_text.as_bytes()).unwrap();
        let palette = Palette::new(Theme::default(), None);
        of(&e, &palette, None).unwrap()
    }

    #[test]
    fn scheme_colours_with_modifiers() {
        // accent1 (#4472C4) lighter 80%: lumMod 20%, lumOff 80%.
        let p = paint(
            r#"<solidFill><schemeClr val="accent1"><lumMod val="20000"/><lumOff val="80000"/></schemeClr></solidFill>"#,
        );
        assert_eq!(p.rgb, Rgb(0xDA, 0xE3, 0xF3));
        // tx1 maps to dk1 (black).
        assert_eq!(
            paint(r#"<solidFill><schemeClr val="tx1"/></solidFill>"#).rgb,
            Rgb(0, 0, 0)
        );
        let half =
            paint(r#"<solidFill><srgbClr val="FF0000"><alpha val="50000"/></srgbClr></solidFill>"#);
        assert_eq!(half.markup(), "rgb(\"#ff000080\")");
        assert_eq!(
            paint(r#"<solidFill><prstClr val="white"/></solidFill>"#).rgb,
            Rgb(255, 255, 255)
        );
    }
}
