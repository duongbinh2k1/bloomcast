//! Visual fidelity (`docs/08-testing-fidelity.md`, Visual layer): rasterize
//! PDF pages in process (hayro, no system tools) and score a candidate PDF
//! against a reference page by page.
//!
//! Scores look only at **ink** (pixels darker than [`INK`]): a page is
//! mostly white paper, which would make any two pages look alike.
//! - `ssim`: mean structural similarity over the 8×8 blocks that have ink
//!   in either page (1 = identical; text in another font scores ~0.5–0.8,
//!   text moved by a line ~0.2).
//! - `ink_diff`: share of inked pixels (in either page) that differ.
//! - `layout`: the same SSIM on a coarse map of ink density (cells of about
//!   3 mm), so the same lines in the same places score high even in
//!   another font, while moved lines, tables or page breaks do not.
//!
//! A page missing from one side scores 0, so a page more or less shows.

use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render};
use serde::Serialize;

/// Gray level below which a pixel is ink.
pub const INK: u8 = 200;
/// Gray difference above which two pixels differ.
const DIFFERENT: u8 = 64;
/// Side of the SSIM blocks, in pixels.
const BLOCK: usize = 8;
/// Side of a layout cell, in millimetres.
const LAYOUT_CELL_MM: f64 = 3.0;
/// Side of the layout SSIM blocks, in cells.
const LAYOUT_BLOCK: usize = 4;

/// One page as 8-bit gray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub width: usize,
    pub height: usize,
    pub gray: Vec<u8>,
}

impl Page {
    /// White outside the page.
    fn at(&self, x: usize, y: usize) -> u8 {
        if x < self.width && y < self.height {
            self.gray[y * self.width + x]
        } else {
            255
        }
    }
}

/// Rasterizes every page at `dpi`.
pub fn rasterize(pdf: &[u8], dpi: f32) -> Result<Vec<Page>, String> {
    let pdf = Pdf::new(Arc::new(pdf.to_vec())).map_err(|e| format!("unreadable PDF: {e:?}"))?;
    let cache = RenderCache::new();
    let scale = dpi / 72.0;
    let settings = RenderSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
        ..RenderSettings::default()
    };
    let interpreter = InterpreterSettings::default();
    Ok(pdf
        .pages()
        .iter()
        .map(|page| {
            let pixmap = render(page, &cache, &interpreter, &settings);
            let gray = pixmap
                .data()
                .iter()
                .map(|p| {
                    // On a white background every pixel is opaque.
                    let luma = 299 * u32::from(p.r) + 587 * u32::from(p.g) + 114 * u32::from(p.b);
                    u8::try_from(luma / 1000).unwrap_or(u8::MAX)
                })
                .collect();
            Page {
                width: usize::from(pixmap.width()),
                height: usize::from(pixmap.height()),
                gray,
            }
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PageScore {
    pub ssim: f64,
    pub layout: f64,
    pub ink_diff: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Score {
    pub reference_pages: usize,
    pub candidate_pages: usize,
    /// One per page of the longer document; a missing page scores 0.
    pub pages: Vec<PageScore>,
    /// Mean page SSIM.
    pub ssim: f64,
    /// Mean page layout score.
    pub layout: f64,
    /// Worst page layout score.
    pub worst: f64,
}

/// Scores two pages rasterized at `dpi` (the smaller one is padded with white).
pub fn compare_pages(reference: &Page, candidate: &Page, dpi: f32) -> PageScore {
    let width = reference.width.max(candidate.width);
    let height = reference.height.max(candidate.height);
    let (mut inked, mut differing) = (0_u64, 0_u64);
    for y in 0..height {
        for x in 0..width {
            let (a, b) = (reference.at(x, y), candidate.at(x, y));
            if a < INK || b < INK {
                inked += 1;
                if a.abs_diff(b) > DIFFERENT {
                    differing += 1;
                }
            }
        }
    }
    let ink_diff = if inked == 0 {
        0.0
    } else {
        differing as f64 / inked as f64
    };
    let cell = ((f64::from(dpi) * LAYOUT_CELL_MM / 25.4).round() as usize).max(1);
    let (a, b) = (
        coarse(reference, cell, width, height),
        coarse(candidate, cell, width, height),
    );
    PageScore {
        ssim: ssim(reference, candidate, width, height, BLOCK),
        layout: ssim(&a, &b, a.width, a.height, LAYOUT_BLOCK),
        ink_diff,
    }
}

/// Ink density per `cell`×`cell` square, as gray (white = no ink), over the
/// `width`×`height` canvas. A cell with any ink counts at least as a light
/// mark, so a thin line still shows.
fn coarse(page: &Page, cell: usize, width: usize, height: usize) -> Page {
    let (w, h) = (width.div_ceil(cell), height.div_ceil(cell));
    let mut gray = Vec::with_capacity(w * h);
    for cy in 0..h {
        for cx in 0..w {
            let mut ink = 0.0;
            let mut count = 0.0;
            for y in cy * cell..((cy + 1) * cell).min(height) {
                for x in cx * cell..((cx + 1) * cell).min(width) {
                    ink += f64::from(255 - page.at(x, y)) / 255.0;
                    count += 1.0;
                }
            }
            let density = if count > 0.0 { ink / count } else { 0.0 };
            let level = if density > 0.0 {
                0.25 + 0.75 * density.min(1.0)
            } else {
                0.0
            };
            gray.push((255.0 * (1.0 - level)).round() as u8);
        }
    }
    Page {
        width: w,
        height: h,
        gray,
    }
}

/// Mean SSIM over the blocks with ink in either page (1 when neither has any).
fn ssim(a: &Page, b: &Page, width: usize, height: usize, block: usize) -> f64 {
    const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
    const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);
    let (mut total, mut blocks) = (0.0, 0_u32);
    for by in (0..height).step_by(block) {
        for bx in (0..width).step_by(block) {
            let mut pixels: Vec<(f64, f64)> = Vec::with_capacity(block * block);
            let mut ink = false;
            for y in by..(by + block).min(height) {
                for x in bx..(bx + block).min(width) {
                    let (p, q) = (a.at(x, y), b.at(x, y));
                    ink |= p < INK || q < INK;
                    pixels.push((f64::from(p), f64::from(q)));
                }
            }
            if !ink {
                continue;
            }
            let n = pixels.len() as f64;
            let (mx, my) = pixels
                .iter()
                .fold((0.0, 0.0), |(sx, sy), (x, y)| (sx + x, sy + y));
            let (mx, my) = (mx / n, my / n);
            let (mut vx, mut vy, mut cov) = (0.0, 0.0, 0.0);
            for (x, y) in &pixels {
                vx += (x - mx) * (x - mx);
                vy += (y - my) * (y - my);
                cov += (x - mx) * (y - my);
            }
            let (vx, vy, cov) = (vx / n, vy / n, cov / n);
            total += ((2.0 * mx * my + C1) * (2.0 * cov + C2))
                / ((mx * mx + my * my + C1) * (vx + vy + C2));
            blocks += 1;
        }
    }
    if blocks == 0 {
        1.0
    } else {
        total / f64::from(blocks)
    }
}

/// Scores a candidate document against a reference, page by page, both
/// rasterized at `dpi`.
pub fn compare(reference: &[Page], candidate: &[Page], dpi: f32) -> Score {
    let count = reference.len().max(candidate.len());
    let pages: Vec<PageScore> = (0..count)
        .map(|i| match (reference.get(i), candidate.get(i)) {
            (Some(a), Some(b)) => compare_pages(a, b, dpi),
            _ => PageScore {
                ssim: 0.0,
                layout: 0.0,
                ink_diff: 1.0,
            },
        })
        .collect();
    let mean = |f: fn(&PageScore) -> f64| {
        if pages.is_empty() {
            1.0
        } else {
            pages.iter().map(f).sum::<f64>() / pages.len() as f64
        }
    };
    let (ssim, layout) = (mean(|p| p.ssim), mean(|p| p.layout));
    let worst = pages.iter().map(|p| p.layout).fold(1.0, f64::min);
    Score {
        reference_pages: reference.len(),
        candidate_pages: candidate.len(),
        pages,
        ssim,
        layout,
        worst,
    }
}

/// A PNG showing both pages: ink in both in gray, only in the reference in
/// red (missing), only in the candidate in blue (extra).
pub fn diff_png(reference: &Page, candidate: &Page) -> Result<Vec<u8>, String> {
    let width = reference.width.max(candidate.width);
    let height = reference.height.max(candidate.height);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let (a, b) = (reference.at(x, y), candidate.at(x, y));
            let pixel = match (a < INK, b < INK) {
                (true, true) if a.abs_diff(b) <= DIFFERENT => [150, 150, 150],
                (true, false) => [220, 30, 30],
                (false, true) | (true, true) => [30, 80, 230],
                (false, false) => [255, 255, 255],
            };
            rgb.extend_from_slice(&pixel);
        }
    }
    let mut out = Vec::new();
    {
        let width = u32::try_from(width).map_err(|e| e.to_string())?;
        let height = u32::try_from(height).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: usize, height: usize, ink: &[(usize, usize)]) -> Page {
        let mut gray = vec![255; width * height];
        for &(x, y) in ink {
            gray[y * width + x] = 0;
        }
        Page {
            width,
            height,
            gray,
        }
    }

    fn square(at: usize) -> Vec<(usize, usize)> {
        (at..at + 6)
            .flat_map(|y| (at..at + 6).map(move |x| (x, y)))
            .collect()
    }

    #[test]
    fn identical_pages_score_one_and_blank_pages_too() {
        let a = page(32, 32, &square(4));
        let score = compare_pages(&a, &a.clone(), 72.0);
        assert!((score.ssim - 1.0).abs() < 1e-9);
        assert!(score.ink_diff.abs() < 1e-9);
        let blank = page(16, 16, &[]);
        assert!((compare_pages(&blank, &blank, 72.0).ssim - 1.0).abs() < 1e-9);
    }

    #[test]
    fn moved_ink_scores_low_and_white_paper_does_not_help() {
        let a = page(64, 64, &square(4));
        let b = page(64, 64, &square(40));
        let score = compare_pages(&a, &b, 72.0);
        assert!(score.ssim < 0.2, "{score:?}");
        assert!((score.ink_diff - 1.0).abs() < 1e-9, "{score:?}");
    }

    #[test]
    fn a_missing_page_scores_zero_and_sizes_may_differ() {
        let a = page(32, 32, &square(4));
        let b = page(30, 34, &square(4));
        let score = compare(&[a.clone(), a.clone()], &[b], 72.0);
        assert_eq!((score.reference_pages, score.candidate_pages), (2, 1));
        assert!(score.pages[0].ssim > 0.99, "{score:?}");
        assert!(score.worst.abs() < 1e-9);
        assert!((score.ssim - 0.5).abs() < 0.01);
    }

    #[test]
    fn layout_forgives_glyph_shapes_but_not_moved_lines() {
        // A "line" of ink at rows 20..26, drawn with two different patterns.
        let line = |pattern: usize, top: usize| -> Vec<(usize, usize)> {
            (top..top + 6)
                .flat_map(|y| (8..200).map(move |x| (x, y)))
                .filter(|(x, y)| (x + y) % pattern == 0)
                .collect()
        };
        let a = page(240, 120, &line(2, 20));
        let other_font = page(240, 120, &line(3, 20));
        let moved = page(240, 120, &line(2, 60));
        let same_place = compare_pages(&a, &other_font, 72.0);
        let elsewhere = compare_pages(&a, &moved, 72.0);
        assert!(same_place.layout > 0.8, "{same_place:?}");
        assert!(same_place.ssim < 0.5, "{same_place:?}");
        assert!(elsewhere.layout < 0.2, "{elsewhere:?}");
    }

    #[test]
    fn diff_png_is_a_png() {
        let png = diff_png(&page(8, 8, &[(1, 1)]), &page(8, 8, &[(2, 2)])).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }
}
