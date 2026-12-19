//! Rows fitted to their text before the workbook is laid out, as Excel
//! fits them when it opens a workbook.
//!
//! A row Excel did not size by hand is as tall as its tallest cell, across
//! every column it prints, also those on other pages: a sheet too wide for
//! a page prints the same rows at the same heights on each. Typst sizes a
//! table's rows from its own cells only, so the heights are measured first:
//! each such row is a page of the measuring document, its cells side by
//! side at their widths, on a page as tall as they are. The pages do not
//! depend on each other, so they are measured on several threads. The
//! measured rows then have fixed heights, so every table's page breaks are
//! known before it is laid out (see `pages`).

use std::sync::Arc;

use super::Workbook;
use super::layout::{self, FitRow, PREAMBLE};
use super::parts::PARTS_PER_THREAD;
use crate::parallel::typeset_all;
use crate::{Error, FontSet};

/// Pages to measure in one go: enough to share the work between threads,
/// few enough that one part is not long.
const PAGES_PER_PART: usize = 500;

/// Fits the rows of a workbook to their text, measuring on up to
/// `threads` threads; afterwards those rows have fixed heights.
pub fn fit_rows(book: &mut Workbook, fonts: &Arc<FontSet>, threads: usize) -> Result<(), Error> {
    let fit = layout::rows_to_fit(book, fonts);
    if fit.rows.is_empty() {
        return Ok(());
    }
    let parts = threads.max(1) * PARTS_PER_THREAD;
    let per_part = fit.pages.len().div_ceil(parts).clamp(1, PAGES_PER_PART);
    let sources: Vec<String> = fit
        .pages
        .chunks(per_part)
        .map(|pages| {
            format!(
                "{PREAMBLE}#set page(width: auto, height: auto, margin: 0pt)\n{}",
                pages.join("#pagebreak()\n")
            )
        })
        .collect();
    let docs = typeset_all(&sources, fonts, &Default::default(), threads)?;
    let heights: Vec<f64> = docs
        .iter()
        .flat_map(|doc| doc.pages().iter().map(|page| page.frame.height().to_pt()))
        .collect();
    if heights.len() != fit.rows.len() {
        return Err(Error::Typeset(format!(
            "measuring {} rows gave {} pages",
            fit.rows.len(),
            heights.len()
        )));
    }
    for (FitRow { sheet, row, scale }, height) in fit.rows.into_iter().zip(heights) {
        let sheet = &mut book.sheets[sheet];
        let stored = sheet.row(row).height.unwrap_or(sheet.default_row);
        let props = sheet.rows.entry(row).or_default();
        // Never shorter than stored: a taller row is kept, as Excel keeps it.
        props.height = Some(stored.max(height / scale));
        props.custom = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Arc<FontSet> {
        Arc::new(FontSet::from_data(
            typst_assets::fonts().map(|data| data.to_vec()),
        ))
    }

    /// The report fixture with a long wrapped name in B5 and column E wide
    /// enough to print on a page of its own.
    fn workbook() -> Workbook {
        let xlsx = std::fs::read(format!(
            "{}/../../fixtures/spreadsheet-report/expected.xlsx",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let mut package = bloomcast_ooxml::Package::read(&xlsx, &Default::default()).unwrap();
        let long = "Máy lọc không khí AD-200, ".repeat(6);
        for (name, from, to) in [
            (
                "xl/styles.xml",
                r#"<cellXfs count="9">"#.to_string(),
                r#"<cellXfs count="10">"#.to_string(),
            ),
            (
                "xl/styles.xml",
                "</cellXfs>".to_string(),
                r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0" applyBorder="1" applyAlignment="1"><alignment wrapText="1"/></xf></cellXfs>"#.to_string(),
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<c r="B5" s="7" t="inlineStr"><is><t xml:space="preserve">Máy lọc không khí AD-200</t>"#.to_string(),
                format!(r#"<c r="B5" s="9" t="inlineStr"><is><t xml:space="preserve">{long}</t>"#),
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<col min="4" max="5" width="16" customWidth="1"/>"#.to_string(),
                r#"<col min="4" max="4" width="16" customWidth="1"/><col min="5" max="5" width="90" customWidth="1"/>"#.to_string(),
            ),
        ] {
            let xml = String::from_utf8(package.part(name).unwrap().to_vec()).unwrap();
            assert!(xml.contains(&from), "{from}");
            package
                .set_part(name, xml.replacen(&from, &to, 1).into_bytes())
                .unwrap();
        }
        crate::sheet::read(&package.write().unwrap(), &fonts()).unwrap()
    }

    #[test]
    fn a_row_of_wrapped_text_is_fitted_and_others_kept() {
        let mut book = workbook();
        // Rows count from 0: Excel's row 5 is 4.
        let before = book.sheets[0]
            .row(4)
            .height
            .unwrap_or(book.sheets[0].default_row);
        fit_rows(&mut book, &fonts(), 2).unwrap();
        let sheet = &book.sheets[0];
        let fitted = sheet.row(4);
        assert!(fitted.custom);
        assert!(fitted.height.unwrap() > 3.0 * before, "{fitted:?}");
        assert!(!sheet.row(6).custom);
    }

    #[test]
    fn rows_are_as_tall_on_every_column_group() {
        let fonts = fonts();
        let mut book = workbook();
        fit_rows(&mut book, &fonts, 1).unwrap();
        let generated = crate::sheet::generate(&book, &fonts, true);
        // Column E prints on a page of its own, its rows as tall as those
        // beside B5's text on the first page.
        let heights: Vec<&str> = generated
            .source
            .split("#table(")
            .skip(1)
            .map(|table| {
                table
                    .split("rows: (")
                    .nth(1)
                    .unwrap()
                    .split(')')
                    .next()
                    .unwrap()
            })
            .collect();
        assert_eq!(heights.len(), 2, "{heights:?}");
        assert_eq!(heights[0], heights[1]);
        assert!(!heights[0].contains("auto"));
    }
}
