//! DrawingML shared by workbooks, slides and charts: sRGB colours and their
//! HSL forms, the theme's colour scheme and styles, colour elements
//! resolved through a palette with PowerPoint's modifiers, shape geometry,
//! and the parts that hold drawings.

pub(crate) mod colour;
mod design;
pub(crate) mod geometry;
mod part;
mod rgb;
mod theme;

pub(crate) use colour::{Paint, Palette};
pub(crate) use design::Design;
pub(crate) use part::{DrawingPart, Layer, emu};
pub(crate) use rgb::{Rgb, from_hsl, hex_rgb, hsl};
pub(crate) use theme::Theme;
