//! QR codes and barcodes drawn from a value's text (`{{%qr x}}`,
//! `{{%barcode x}}`), as PNG pictures that go through the image pipeline.

mod code128;
mod png;
mod qr;

use serde::{Deserialize, Serialize};

use crate::syntax::TagOption;

/// Pixels per QR module, and modules of light margin around the symbol.
const QR_SCALE: u32 = 4;
const QR_QUIET: u32 = 4;
/// Pixels per barcode module, the bars' height in pixels, and the light
/// margin on each side in modules.
const BAR_SCALE: u32 = 2;
const BAR_HEIGHT: u32 = 60;
const BAR_QUIET: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeKind {
    /// A QR code (byte mode), with error correction `level` (L, M, Q, H).
    Qr,
    /// A Code 128 barcode.
    Barcode,
}

impl CodeKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Qr => "qr",
            Self::Barcode => "barcode",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "qr" => Some(Self::Qr),
            "barcode" => Some(Self::Barcode),
            _ => None,
        }
    }

    /// Options of a code tag besides `width` and `height`.
    pub(crate) fn extra_options(self) -> &'static [&'static str] {
        match self {
            Self::Qr => &["level"],
            Self::Barcode => &[],
        }
    }

    /// Checks the options that are not sizes.
    pub(crate) fn check(self, options: &[TagOption]) -> Result<(), String> {
        options
            .iter()
            .filter(|o| o.name == "level")
            .try_for_each(|o| match qr::Level::parse(&o.value) {
                Some(_) => Ok(()),
                None => Err(format!(
                    "invalid level \"{}\": expected L, M, Q or H",
                    o.value
                )),
            })
    }
}

/// The PNG picture of `text` as a code of `kind`.
pub(crate) fn draw(kind: CodeKind, text: &str, options: &[TagOption]) -> Result<Vec<u8>, String> {
    match kind {
        CodeKind::Qr => {
            let level = options
                .iter()
                .find(|o| o.name == "level")
                .and_then(|o| qr::Level::parse(&o.value))
                .unwrap_or(qr::Level::Medium);
            let symbol = qr::Qr::encode(text.as_bytes(), level)
                .ok_or("the text is too long for a QR code")?;
            let modules = u32::try_from(symbol.size).map_err(|e| e.to_string())? + 2 * QR_QUIET;
            let side = modules * QR_SCALE;
            Ok(png::encode(side, side, |x, y| {
                let (mx, my) = (x / QR_SCALE, y / QR_SCALE);
                let inside = |m: u32| (QR_QUIET..modules - QR_QUIET).contains(&m);
                inside(mx)
                    && inside(my)
                    && symbol.dark((mx - QR_QUIET) as usize, (my - QR_QUIET) as usize)
            }))
        }
        CodeKind::Barcode => {
            let widths = code128::encode(text)?;
            let mut bars: Vec<bool> = vec![false; BAR_QUIET as usize];
            for (i, &w) in widths.iter().enumerate() {
                bars.extend(std::iter::repeat_n(i % 2 == 0, usize::from(w)));
            }
            bars.extend(std::iter::repeat_n(false, BAR_QUIET as usize));
            let width = u32::try_from(bars.len()).map_err(|e| e.to_string())? * BAR_SCALE;
            Ok(png::encode(width, BAR_HEIGHT, |x, _| {
                bars[(x / BAR_SCALE) as usize]
            }))
        }
    }
}
