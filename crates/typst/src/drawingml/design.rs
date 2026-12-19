//! What a theme gives the shapes drawn with it: colours, the major and
//! minor fonts, and the line, fill and background styles shapes refer to
//! by index (`a:fmtScheme`).

use super::{Palette, Theme};
use crate::xml::Element;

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

impl Design {
    /// From a theme part's root (`a:theme`), its colours mapped by
    /// `colour_map` (a slide master's `p:clrMap`); Office's defaults when
    /// there is no theme.
    pub fn read(theme: Option<&Element>, colour_map: Option<&Element>) -> Self {
        let elements = theme.and_then(|t| t.child("themeElements"));
        let fonts = elements.and_then(|e| e.child("fontScheme"));
        let face = |kind: &str| {
            fonts
                .and_then(|f| f.child(kind))
                .and_then(|f| f.child("latin"))
                .and_then(|l| l.attr("typeface"))
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        };
        let format = elements.and_then(|e| e.child("fmtScheme"));
        let list = |name: &str| {
            format
                .and_then(|f| f.child(name))
                .map(|l| l.elements().cloned().collect())
                .unwrap_or_default()
        };
        Design {
            palette: Palette::new(Theme::read(theme), colour_map),
            major: face("majorFont"),
            minor: face("minorFont"),
            lines: list("lnStyleLst"),
            fills: list("fillStyleLst"),
            backgrounds: list("bgFillStyleLst"),
        }
    }
}

impl Default for Design {
    /// Office's theme.
    fn default() -> Self {
        Design::read(None, None)
    }
}
