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
                "<c r=\"Z1\"><f>SUM([1]Other!A1:A3)</f></c><c r=\"A1\"",
                1,
            )
    });
    assert_eq!(
        xlsx_formula_problems(&xlsx, &fonts()).unwrap(),
        vec!["reference to another workbook", "function NOSUCHFN"]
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
fn headings_and_header_fields_print() {
    let xlsx = report_with(|xml| {
        xml.replace("<pageMargins", r#"<printOptions headings="1"/><pageMargins"#)
            .replace(
                "</worksheet>",
                "<headerFooter><oddHeader>&amp;L&amp;F&amp;C&amp;D &amp;T&amp;R&amp;A</oddHeader></headerFooter></worksheet>",
            )
    });
    let options = Options {
        // 2026-12-20 18:05 UTC.
        created: Some(1_797_789_900),
        ..Options::default()
    };
    let rendered = convert_xlsx(&xlsx, &fonts(), options).unwrap();
    assert!(
        rendered.unsupported.is_empty(),
        "{:?}",
        rendered.unsupported
    );
    // Column letters above, row numbers to the left, framed.
    for heading in ["[A]", "[E]", "[1]", "[12]"] {
        assert!(rendered.source.contains(heading), "missing {heading}");
    }
    assert!(rendered.source.contains("align: center + horizon, stroke:"));
    // Cells move right and down past them.
    assert!(rendered.source.contains("table.cell(x: 1, y: 1"));
    for field in ["document.xlsx", "12/20/2026", "6:05 PM"] {
        assert!(rendered.source.contains(field), "missing {field}");
    }
    // A picture in the header still falls back.
    let pictured = report_with(|xml| {
        xml.replace(
            "</worksheet>",
            r#"<legacyDrawingHF r:id="rId9"/></worksheet>"#,
        )
    });
    assert!(
        xlsx_gaps(&pictured, &fonts())
            .unwrap()
            .contains("header-fields")
    );
}

/// The report fixture with a drawing: a picture, a preset arrow with text,
/// a custom outline, and a shape not printed.
fn report_with_drawing() -> Vec<u8> {
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    let mut package = bloomcast_ooxml::Package::read(&report(), &Default::default()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = String::from_utf8(package.part(sheet).unwrap().to_vec()).unwrap();
    let xml = xml.replacen(
        "</worksheet>",
        r#"<drawing r:id="rIdDrawing1"/></worksheet>"#,
        1,
    );
    package.set_part(sheet, xml.into_bytes()).unwrap();
    let anchor = |from: (u32, u32), to: (u32, u32), body: &str, data: &str| {
        format!(
            "<xdr:twoCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{body}<xdr:clientData{data}/></xdr:twoCellAnchor>",
            from.1, from.0, to.1, to.0
        )
    };
    // Frames in EMU that the anchors stretch: 1,270,000 EMU = 100 pt.
    let xfrm =
        r#"<a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="1270000" cy="635000"/></a:xfrm>"#;
    let picture = format!(
        r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Logo"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rIdImage1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{xfrm}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>"#
    );
    let arrow = format!(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="Arrow"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}<a:prstGeom prst="notchedRightArrow"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></xdr:spPr><xdr:txBody><a:bodyPr anchor="ctr"/><a:p><a:pPr algn="ctr"/><a:r><a:t>Tăng trưởng</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#
    );
    let custom = format!(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="4" name="Wave"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}<a:custGeom><a:avLst/><a:gdLst/><a:pathLst><a:path w="100" h="50"><a:moveTo><a:pt x="0" y="25"/></a:moveTo><a:cubicBezTo><a:pt x="25" y="0"/><a:pt x="75" y="50"/><a:pt x="100" y="25"/></a:cubicBezTo></a:path></a:pathLst></a:custGeom><a:noFill/><a:ln w="19050"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:ln></xdr:spPr></xdr:sp>"#
    );
    let unprinted = format!(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="5" name="Note"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}<a:prstGeom prst="star5"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="ABCDEF"/></a:solidFill></xdr:spPr></xdr:sp>"#
    );
    let drawing = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{}{}{}{}</xdr:wsDr>"#,
        anchor((11, 1), (14, 2), &picture, ""),
        anchor((11, 3), (14, 5), &arrow, ""),
        anchor((15, 1), (18, 3), &custom, ""),
        anchor((15, 3), (18, 5), &unprinted, r#" fPrintsWithSheet="0""#),
    );
    package
        .set_part("xl/drawings/drawing1.xml", drawing.into_bytes())
        .unwrap();
    package
        .ensure_override_content_type(
            "/xl/drawings/drawing1.xml",
            "application/vnd.openxmlformats-officedocument.drawing+xml",
        )
        .unwrap();
    package
        .add_relationship(
            sheet,
            "rIdDrawing1",
            &format!("{REL}drawing"),
            "../drawings/drawing1.xml",
        )
        .unwrap();
    let png = std::fs::read(format!(
        "{}/../../fixtures/images/src/media/sample.png",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    package.set_part("xl/media/image1.png", png).unwrap();
    package
        .ensure_default_content_type("png", "image/png")
        .unwrap();
    package
        .add_relationship(
            "xl/drawings/drawing1.xml",
            "rIdImage1",
            &format!("{REL}image"),
            "../media/image1.png",
        )
        .unwrap();
    package.write().unwrap()
}

#[test]
fn pictures_and_shapes_are_drawn_over_the_cells() {
    let rendered = convert_xlsx(&report_with_drawing(), &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    assert!(
        rendered.unsupported.is_empty(),
        "{:?}",
        rendered.unsupported
    );
    // The picture, from the drawing's relationships.
    assert!(
        source.contains("image(\"sheet0-drawing0/media/1.png\""),
        "{source}"
    );
    // A preset outside the hand-drawn few, from the standard's definition,
    // with its text in Excel's default size.
    assert!(source.contains("curve(fill: rgb(\"#4472c4\")"), "{source}");
    assert!(source.contains("size: 11pt"));
    assert!(source.contains("Tăng trưởng"));
    // The custom outline: a stroked curve, unfilled.
    assert!(source.contains("curve(fill: none, stroke: 1.5pt + rgb(\"#c00000\"), curve.move("));
    assert!(source.contains("curve.cubic("));
    // Not printed.
    assert!(!source.contains("#abcdef"));
}
