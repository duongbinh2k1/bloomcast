//! `FontSet`: the only fonts the Typst backend sees (no system fonts, so output
//! is identical on every machine), plus the Word → available family mapping.

use std::path::Path;

use typst::foundations::Bytes;
use typst::text::{Font, FontBook, FontStretch};
use typst::utils::LazyHash;

/// Metric-compatible substitutes first, then same-class fallbacks.
const SUBSTITUTES: &[(&str, &[&str])] = &[
    (
        "times new roman",
        &["Liberation Serif", "Tinos", "DejaVu Serif"],
    ),
    ("times", &["Liberation Serif", "Tinos"]),
    ("arial", &["Liberation Sans", "Arimo", "DejaVu Sans"]),
    ("helvetica", &["Liberation Sans", "Arimo"]),
    ("calibri", &["Carlito", "Liberation Sans"]),
    ("cambria", &["Caladea", "Liberation Serif"]),
    (
        "courier new",
        &["Liberation Mono", "Cousine", "DejaVu Sans Mono"],
    ),
    ("tahoma", &["DejaVu Sans", "Liberation Sans"]),
    ("verdana", &["DejaVu Sans", "Liberation Sans"]),
    ("segoe ui", &["Selawik", "Liberation Sans", "DejaVu Sans"]),
    ("georgia", &["Gelasio", "DejaVu Serif", "Liberation Serif"]),
    ("aptos", &["Liberation Sans", "Carlito"]),
];

/// Used when a run names no font, or a font nothing maps to.
const DEFAULT_FAMILIES: &[&str] = &["Liberation Serif", "Tinos", "DejaVu Serif"];

/// Word's line metrics of a face, in em: ascent + descent + line gap = single spacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
    pub ascent: f64,
    pub descent: f64,
    pub gap: f64,
}

impl LineMetrics {
    pub fn single(&self) -> f64 {
        self.ascent + self.descent + self.gap
    }
}

const FALLBACK_METRICS: LineMetrics = LineMetrics {
    ascent: 0.891,
    descent: 0.216,
    gap: 0.042,
};

pub struct FontSet {
    fonts: Vec<Font>,
    book: LazyHash<FontBook>,
}

impl std::fmt::Debug for FontSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSet")
            .field("faces", &self.fonts.len())
            .finish()
    }
}

impl FontSet {
    /// Every face in the given font files (TTF/OTF/TTC data).
    pub fn from_data(files: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let fonts: Vec<Font> = files
            .into_iter()
            .flat_map(|data| Font::iter(Bytes::new(data)))
            .collect();
        let book = LazyHash::new(FontBook::from_fonts(&fonts));
        Self { fonts, book }
    }

    /// Every `.ttf`/`.otf`/`.ttc` file in `dir` and its subfolders (a few
    /// levels deep, as in `/usr/share/fonts/truetype/<package>/`).
    pub fn from_dir(dir: &Path) -> std::io::Result<Self> {
        let mut files = Vec::new();
        collect_fonts(dir, 0, &mut files)?;
        Ok(Self::from_data(files))
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    pub(crate) fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    pub(crate) fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn has(&self, family: &str) -> bool {
        self.book.contains_family(&family.to_lowercase())
    }

    /// The family to typeset a Word font with, and whether it was substituted.
    pub fn resolve(&self, word: Option<&str>) -> (String, bool) {
        if let Some(name) = word {
            if self.has(name) {
                return (name.to_string(), false);
            }
            let key = name.to_lowercase();
            if let Some((_, subs)) = SUBSTITUTES.iter().find(|(w, _)| *w == key)
                && let Some(found) = subs.iter().find(|s| self.has(s))
            {
                return ((*found).to_string(), true);
            }
        }
        let fallback = DEFAULT_FAMILIES
            .iter()
            .find(|s| self.has(s))
            .map(|s| (*s).to_string())
            .or_else(|| self.fonts.first().map(|f| f.info().family.clone()))
            .unwrap_or_else(|| "Liberation Serif".to_string());
        (fallback, word.is_some())
    }

    /// The upright face of `family` closest to regular (or bold) weight, of
    /// normal width as Typst picks it: Arial Narrow is a face of Arial.
    fn face(&self, family: &str, bold: bool) -> Option<&Font> {
        let weight = if bold { 700 } else { 400 };
        self.book
            .select_family(&family.to_lowercase())
            .filter_map(|i| self.fonts.get(i))
            .min_by_key(|f| {
                let v = f.info().variant;
                (
                    v.stretch.distance(FontStretch::NORMAL),
                    v.weight.to_number().abs_diff(weight),
                    v.style != Default::default(),
                )
            })
    }

    /// Width of `text` in ems (sum of glyph advances, no kerning); `None`
    /// when the face or a glyph is missing.
    pub fn advance(&self, family: &str, bold: bool, text: &str) -> Option<f64> {
        let font = self.face(family, bold)?;
        let face = ttf_parser::Face::parse(font.data(), font.index()).ok()?;
        let upem = f64::from(face.units_per_em());
        if upem <= 0.0 {
            return None;
        }
        let mut total = 0.0;
        for c in text.chars() {
            let glyph = face.glyph_index(c)?;
            total += f64::from(face.glyph_hor_advance(glyph)?);
        }
        Some(total / upem)
    }

    /// Word line metrics of the regular face of `family`.
    pub fn line_metrics(&self, family: &str) -> LineMetrics {
        let Some(font) = self.face(family, false) else {
            return FALLBACK_METRICS;
        };
        let Ok(face) = ttf_parser::Face::parse(font.data(), font.index()) else {
            return FALLBACK_METRICS;
        };
        let upem = f64::from(face.units_per_em());
        if upem <= 0.0 {
            return FALLBACK_METRICS;
        }
        LineMetrics {
            ascent: f64::from(face.ascender()) / upem,
            descent: -f64::from(face.descender()) / upem,
            gap: f64::from(face.line_gap()) / upem,
        }
    }
}

const MAX_FONT_DIR_DEPTH: usize = 4;

fn collect_fonts(dir: &Path, depth: usize, files: &mut Vec<Vec<u8>>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth < MAX_FONT_DIR_DEPTH {
                collect_fonts(&path, depth + 1, files)?;
            }
            continue;
        }
        let is_font = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"));
        if is_font {
            files.push(std::fs::read(&path)?);
        }
    }
    Ok(())
}
