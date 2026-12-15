//! Typst backend: spreadsheets printed to PDF.

mod common;

use bloomcast_typst::{Error, Options, convert_xlsx, xlsx_gaps};
use common::{BEST_EFFORT, fonts};

fn report() -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/spreadsheet-report/expected.xlsx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// The report fixture with its worksheet XML edited.
fn report_with(edit: impl Fn(String) -> String) -> Vec<u8> {
    let mut package = bloomcast_ooxml::Package::read(&report(), &Default::default()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(package.part(sheet).unwrap().to_vec()).unwrap();
    package.set_part(sheet, edit(xml).into_bytes()).unwrap();
    package.write().unwrap()
}

#[test]
fn report_prints_with_computed_formulas() {
    let rendered = convert_xlsx(&report(), &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 1);
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(
        rendered.unsupported.is_empty(),
        "{:?}",
        rendered.unsupported
    );
    // Products, their sum, the tax rounded and the total, as the number
    // format shows them.
    for shown in ["55,080,000", "190,665,000", "15,253,200", "205,918,200"] {
        assert!(rendered.source.contains(shown), "missing {shown}");
    }
    // The count of items, and the header row's fill.
    assert!(rendered.source.contains("#\"4\""));
    assert!(rendered.source.contains("fill: rgb("));
}

#[test]
fn unknown_functions_fall_back() {
    let xlsx = report_with(|xml| xml.replace("<f>E9+E10</f>", "<f>NOSUCHFN(E9)</f>"));
    match convert_xlsx(&xlsx, &fonts(), Options::default()) {
        Err(Error::Unsupported(features)) => assert_eq!(features, vec!["formulas"]),
        other => panic!("expected unsupported, got {:?}", other.map(|r| r.pages)),
    }
    assert!(xlsx_gaps(&xlsx, &fonts()).unwrap().contains("formulas"));
    let rendered = convert_xlsx(&xlsx, &fonts(), BEST_EFFORT).unwrap();
    assert!(rendered.unsupported.contains("formulas"));
}

#[test]
fn manual_row_breaks_start_pages() {
    let xlsx = report_with(|xml| {
        xml.replace(
            "</worksheet>",
            r#"<rowBreaks count="1" manualBreakCount="1"><brk id="8" max="16383" man="1"/></rowBreaks></worksheet>"#,
        )
    });
    let rendered = convert_xlsx(&xlsx, &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 2);
}

#[test]
fn hidden_rows_and_columns_are_not_printed() {
    let xlsx = report_with(|xml| {
        xml.replace(
            r#"<col min="2" max="2" width="34" customWidth="1"/>"#,
            r#"<col min="2" max="2" width="34" customWidth="1" hidden="1"/>"#,
        )
    });
    let rendered = convert_xlsx(&xlsx, &fonts(), Options::default()).unwrap();
    assert!(!rendered.source.contains("AD-200"));
}
