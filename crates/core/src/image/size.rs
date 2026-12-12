//! Image sizes: `width="4cm"`, `height="auto"`, and fitting them to an image.

use crate::syntax::TagOption;

/// EMU (English Metric Units) per unit.
const UNITS: &[(&str, f64)] = &[
    ("cm", 360_000.0),
    ("mm", 36_000.0),
    ("in", 914_400.0),
    ("pt", 12_700.0),
    ("px", 9_525.0),
    ("emu", 1.0),
];
/// EMU per pixel at 96 dpi.
pub(crate) const EMU_PER_PX: u64 = 9_525;
/// Largest accepted side: 100 inches (Word's page is at most 22 inches).
const MAX_EMU: f64 = 100.0 * 914_400.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Length {
    /// From the other side and the image's aspect ratio, or the natural size.
    #[default]
    Auto,
    Emu(u64),
}

impl Length {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        let split = text
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(text.len());
        let (number, unit) = text.split_at(split);
        let factor = UNITS
            .iter()
            .find(|(name, _)| unit.trim().eq_ignore_ascii_case(name))
            .map(|(_, factor)| *factor);
        let emu = number.parse::<f64>().ok().zip(factor).map(|(n, f)| n * f);
        match emu {
            Some(emu) if (1.0..=MAX_EMU).contains(&emu) => {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // positive and at most MAX_EMU
                Ok(Self::Emu(emu.round() as u64))
            }
            _ => Err(format!(
                "invalid size \"{text}\": expected a positive number with a unit (cm, mm, in, pt, px) or \"auto\""
            )),
        }
    }
}

/// The `width`/`height` options of an image tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Size {
    pub width: Length,
    pub height: Length,
}

impl Size {
    pub(crate) fn from_options(options: &[TagOption]) -> Result<Self, String> {
        let mut size = Self::default();
        let mut explicit_auto = 0;
        for option in options {
            let length = Length::parse(&option.value)?;
            explicit_auto += usize::from(length == Length::Auto);
            match option.name.as_str() {
                "width" => size.width = length,
                "height" => size.height = length,
                other => return Err(format!("unknown image option \"{other}\"")),
            }
        }
        if explicit_auto == 2 {
            return Err("width and height cannot both be \"auto\"".to_string());
        }
        Ok(size)
    }

    /// The extent (cx, cy) in EMU for an image of `natural` pixels; `fallback`
    /// is used when neither side is given (the sample image's size, if any).
    pub(crate) fn fit(self, natural: (u32, u32), fallback: Option<(u64, u64)>) -> (u64, u64) {
        let (w, h) = (u64::from(natural.0.max(1)), u64::from(natural.1.max(1)));
        let scale = |side: u64, num: u64, den: u64| (side * num + den / 2) / den;
        match (self.width, self.height) {
            (Length::Emu(cx), Length::Emu(cy)) => (cx, cy),
            (Length::Emu(cx), Length::Auto) => (cx, scale(cx, h, w).max(1)),
            (Length::Auto, Length::Emu(cy)) => (scale(cy, w, h).max(1), cy),
            (Length::Auto, Length::Auto) => fallback.unwrap_or((w * EMU_PER_PX, h * EMU_PER_PX)),
        }
    }
}
