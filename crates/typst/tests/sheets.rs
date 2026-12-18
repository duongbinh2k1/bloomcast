//! Typst backend: spreadsheets printed to PDF.

mod common;

use bloomcast_typst::{Error, Options, convert_xlsx, xlsx_formula_problems, xlsx_gaps};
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
fn formula_problems_name_each_reason_once() {
    assert!(
        xlsx_formula_problems(&report(), &fonts())
            .unwrap()
            .is_empty()
    );
    let xlsx = report_with(|xml| {
        xml.replace("<f>E9+E10</f>", "<f>NOSUCHFN(E9)</f>")
            .replacen(
                "<c r=\"A1\"",
                "<c r=\"Z1\"><f>SUM({1,2})</f></c><c r=\"A1\"",
                1,
            )
    });
    assert_eq!(
        xlsx_formula_problems(&xlsx, &fonts()).unwrap(),
        vec!["array constant {…}", "function NOSUCHFN"]
    );
}

#[test]
fn shared_strings_past_the_limit_are_refused() {
    // One 1 MiB string shared by 70 cells: 70 MiB of cell text.
    let big = "x".repeat(1 << 20);
    let mut package = bloomcast_ooxml::Package::read(&report(), &Default::default()).unwrap();
    let sst = format!(
        r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>{big}</t></si></sst>"#
    );
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(package.part(sheet).unwrap().to_vec()).unwrap();
    let cells: String = (1..=70)
        .map(|r| {
            format!(
                r#"<row r="{}"><c r="A{}" t="s"><v>0</v></c></row>"#,
                100 + r,
                100 + r
            )
        })
        .collect();
    let xml = xml.replace("</sheetData>", &format!("{cells}</sheetData>"));
    package.set_part(sheet, xml.into_bytes()).unwrap();
    package
        .set_part("xl/sharedStrings.xml", sst.into_bytes())
        .unwrap();
    let xlsx = package.write().unwrap();
    match convert_xlsx(&xlsx, &fonts(), Options::default()) {
        Err(Error::Package(message)) => assert!(message.contains("safety limit"), "{message}"),
        other => panic!("expected a package error, got {:?}", other.map(|r| r.pages)),
    }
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

#[test]
fn sheets_past_the_cell_limit_fall_back() {
    // 260 columns × 200 rows, without the fixture's print area: 52,000
    // printed cells.
    let rows: String = (100..300)
        .map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="IZ{r}"><v>2</v></c></row>"#))
        .collect();
    let mut package = bloomcast_ooxml::Package::read(&report(), &Default::default()).unwrap();
    for (part, from, to) in [
        (
            "xl/worksheets/sheet1.xml",
            "</sheetData>".to_string(),
            format!("{rows}</sheetData>"),
        ),
        (
            "xl/workbook.xml",
            "_xlnm.Print_Area".to_string(),
            "Unused".to_string(),
        ),
    ] {
        let xml = String::from_utf8(package.part(part).unwrap().to_vec()).unwrap();
        package
            .set_part(part, xml.replace(&from, &to).into_bytes())
            .unwrap();
    }
    let xlsx = package.write().unwrap();
    assert!(xlsx_gaps(&xlsx, &fonts()).unwrap().contains("large-sheets"));
    assert!(
        !xlsx_gaps(&report(), &fonts())
            .unwrap()
            .contains("large-sheets")
    );
}
