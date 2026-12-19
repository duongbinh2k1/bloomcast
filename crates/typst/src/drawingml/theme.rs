//! The theme's colour scheme (`a:clrScheme`), shared by workbooks, slides
//! and charts.

use super::rgb::{Rgb, hex_rgb};
use crate::xml::Element;

/// Theme colour slots in the order cells index them (`theme="n"`): Excel
/// swaps the first two pairs of the scheme (light before dark).
#[derive(Debug, Clone)]
pub struct Theme {
    colours: [Rgb; 12],
}

/// Theme slot names, in the order of `Theme::colours`.
const SLOTS: [&str; 12] = [
    "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// The Office theme colours, used when the package has no theme.
const OFFICE_THEME: [Rgb; 12] = [
    Rgb(0xFF, 0xFF, 0xFF),
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xE7, 0xE6, 0xE6),
    Rgb(0x44, 0x54, 0x6A),
    Rgb(0x44, 0x72, 0xC4),
    Rgb(0xED, 0x7D, 0x31),
    Rgb(0xA5, 0xA5, 0xA5),
    Rgb(0xFF, 0xC0, 0x00),
    Rgb(0x5B, 0x9B, 0xD5),
    Rgb(0x70, 0xAD, 0x47),
    Rgb(0x05, 0x63, 0xC1),
    Rgb(0x95, 0x4F, 0x72),
];

impl Default for Theme {
    fn default() -> Self {
        Self {
            colours: OFFICE_THEME,
        }
    }
}

impl Theme {
    pub fn read(theme: Option<&Element>) -> Self {
        let Some(scheme) = theme
            .and_then(|t| t.child("themeElements"))
            .and_then(|e| e.child("clrScheme"))
        else {
            return Self::default();
        };
        let mut colours = OFFICE_THEME;
        for (slot, name) in SLOTS.iter().enumerate() {
            let Some(entry) = scheme.child(name) else {
                continue;
            };
            let value = entry
                .child("srgbClr")
                .and_then(|c| c.attr("val"))
                .or_else(|| entry.child("sysClr").and_then(|c| c.attr("lastClr")));
            if let Some(rgb) = value.and_then(hex_rgb) {
                colours[slot] = rgb;
            }
        }
        Self { colours }
    }

    /// A theme colour by its index, as cells give it (`theme="n"`).
    pub fn indexed(&self, index: usize) -> Option<Rgb> {
        self.colours.get(index).copied()
    }

    /// A theme colour by its slot name (`dk1`, `accent2`…).
    pub fn named(&self, name: &str) -> Option<Rgb> {
        SLOTS
            .iter()
            .position(|s| *s == name)
            .map(|i| self.colours[i])
    }
}
