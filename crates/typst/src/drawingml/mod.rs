//! DrawingML shared by workbooks, slides and charts: sRGB colours and their
//! HSL forms, the theme's colour scheme, and colour elements resolved
//! through a palette with PowerPoint's modifiers.

pub(crate) mod colour;
mod rgb;
mod theme;

pub(crate) use colour::{Paint, Palette};
pub(crate) use rgb::{Rgb, from_hsl, hex_rgb, hsl};
pub(crate) use theme::Theme;
