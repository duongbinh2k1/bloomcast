//! Typst backend on the public fixtures, with Typst's bundled fonts.

use std::sync::Arc;

use docgen_typst::model::{Block, Inline};
use docgen_typst::{Error, FontSet, Mode, Options, convert, read_model, typst_source};

fn fonts() -> Arc<FontSet> {
    Arc::new(FontSet::from_data(
        typst_assets::fonts().map(|data| data.to_vec()),
    ))
}

fn fixture(case: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/{case}/expected.docx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// A fixture package whose body is replaced by `body` (WordprocessingML).
fn docx_with_body(body: &str) -> Vec<u8> {
    docx_from("invoice-basic", body)
}

/// A fixture's package with its document body replaced.
fn docx_from(case: &str, body: &str) -> Vec<u8> {
    let mut package = docgen_ooxml::Package::read(&fixture(case), &Default::default()).unwrap();
    let main = package.main_document().unwrap();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#
    );
    package.set_part(&main, xml.into_bytes()).unwrap();
    package.write().unwrap()
}

const BEST_EFFORT: Options = Options {
    mode: Mode::BestEffort,
    pdf_a: false,
    created: None,
};

#[test]
fn every_fixture_converts_to_pdf_in_best_effort_mode() {
    let fonts = fonts();
    let root = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut seen = 0;
    for entry in std::fs::read_dir(root).unwrap().flatten() {
        let path = entry.path().join("expected.docx");
        let Ok(docx) = std::fs::read(&path) else {
            continue;
        };
        let rendered = convert(&docx, &fonts, BEST_EFFORT)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(rendered.pdf.starts_with(b"%PDF"), "{}", path.display());
        assert!(rendered.pages >= 1);
        seen += 1;
    }
    assert!(seen >= 9, "only {seen} fixtures found");
}

#[test]
fn strict_mode_refuses_documents_outside_the_subset() {
    let equation = docx_with_body(
        r#"<w:p><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/></w:p>"#,
    );
    let error = convert(&equation, &fonts(), Options::default()).unwrap_err();
    let Error::Unsupported(features) = error else {
        panic!("expected Unsupported, got {error:?}");
    };
    assert!(features.contains(&"equations"), "{features:?}");
}

#[test]
fn pictures_are_drawn_from_the_package() {
    let model = read_model(&fixture("images")).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    assert!(!model.files.is_empty());
    let pictures = model.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p),
            _ => None,
        })
        .flat_map(|p| &p.inlines)
        .filter(|i| matches!(i, Inline::Image(_)))
        .count();
    assert!(pictures > 0);
    let rendered = convert(&fixture("images"), &fonts(), Options::default()).unwrap();
    assert!(rendered.pdf.starts_with(b"%PDF"));
}

#[test]
fn headers_and_footers_carry_page_numbers() {
    let body = r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r><w:r><w:t>Two</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rIdH" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><w:footerReference w:type="default" r:id="rIdF" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><w:titlePg/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440" w:header="720" w:footer="720"/></w:sectPr>"#;
    let mut package =
        docgen_ooxml::Package::read(&docx_with_body(body), &Default::default()).unwrap();
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    package
        .set_part(
            "word/header9.xml",
            format!(r#"<w:hdr {w}><w:p><w:r><w:t>Running head</w:t></w:r></w:p></w:hdr>"#)
                .into_bytes(),
        )
        .unwrap();
    package
        .set_part(
            "word/footer9.xml",
            format!(r#"<w:ftr {w}><w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> of </w:t></w:r><w:fldSimple w:instr="NUMPAGES"><w:r><w:t>9</w:t></w:r></w:fldSimple></w:p></w:ftr>"#)
                .into_bytes(),
        )
        .unwrap();
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    package
        .add_relationship(
            "word/document.xml",
            "rIdH",
            &format!("{rel}header"),
            "header9.xml",
        )
        .unwrap();
    package
        .add_relationship(
            "word/document.xml",
            "rIdF",
            &format!("{rel}footer"),
            "footer9.xml",
        )
        .unwrap();
    let docx = package.write().unwrap();

    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    let section = &model.sections[0];
    assert!(section.page.title_page);
    assert!(section.headers.default.is_some() && section.footers.default.is_some());
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains("counter(page).display()"), "{source}");
    assert!(source.contains("counter(page).final()"), "{source}");
    assert!(
        !source.contains(r#"#"9""#),
        "cached field results are dropped: {source}"
    );
    // titlePg without a first-page header: page 1 has none.
    assert!(
        source.contains("if p == locate(<docgen-section-0>).page() { none }"),
        "{source}"
    );

    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 2);
}

#[test]
fn numbered_and_bulleted_lists_get_their_labels() {
    let model = read_model(&fixture("lists-vietnamese-text")).unwrap();
    assert!(
        !model.unsupported.contains("numbering"),
        "{:?}",
        model.unsupported
    );
    let labels: Vec<&str> = model.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => p.label.as_ref().map(|l| l.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(!labels.is_empty());
    assert!(labels.iter().all(|l| !l.is_empty()), "{labels:?}");
    // The fixture also has a header, still outside the strict subset.
    convert(&fixture("lists-vietnamese-text"), &fonts(), BEST_EFFORT).unwrap();
}

#[test]
fn footnotes_go_to_the_page_bottom() {
    let mut package = docgen_ooxml::Package::read(
        &docx_with_body(
            r#"<w:p><w:r><w:t>Body</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#,
        ),
        &Default::default(),
    )
    .unwrap();
    package
        .set_part(
            "word/footnotes.xml",
            r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>Ghi chú</w:t></w:r></w:p></w:footnote></w:footnotes>"#.as_bytes().to_vec(),
        )
        .unwrap();
    let docx = package.write().unwrap();
    let source = typst_source(&docx, &fonts()).unwrap();
    // Note lines get Word's line box, like body paragraphs.
    assert!(
        source.contains("#footnote[#[#set text(top-edge: "),
        "{source}"
    );
    // The separator paragraph's height clears the text above the notes.
    assert!(!source.contains("clearance: 12pt"), "{source}");
    assert!(source.contains("Ghi chú"), "{source}");
    convert(&docx, &fonts(), Options::default()).unwrap();
}

#[test]
fn strict_mode_accepts_a_document_inside_the_subset() {
    let rendered = convert(&fixture("formatters-vi"), &fonts(), Options::default()).unwrap();
    assert!(rendered.unsupported.is_empty());
    assert_eq!(rendered.pages, 1);
}

#[test]
fn pdf_a_is_produced_on_request() {
    let mut options = Options {
        mode: Mode::BestEffort,
        pdf_a: true,
        created: None,
    };
    assert!(matches!(
        convert(&fixture("formatters-vi"), &fonts(), options),
        Err(Error::Export(_))
    ));
    options.created = Some(1_797_064_215);
    let rendered = convert(&fixture("formatters-vi"), &fonts(), options).unwrap();
    let text = String::from_utf8_lossy(&rendered.pdf);
    assert!(text.contains("pdfaid"), "PDF/A metadata missing");
}

#[test]
fn output_is_deterministic() {
    let fonts = fonts();
    let a = convert(&fixture("invoice-basic"), &fonts, BEST_EFFORT).unwrap();
    let b = convert(&fixture("invoice-basic"), &fonts, BEST_EFFORT).unwrap();
    assert_eq!(a.pdf, b.pdf);
}

#[test]
fn model_keeps_vietnamese_text_and_merged_cells() {
    let model = read_model(&fixture("table-loops-merged-cells")).unwrap();
    let table = model.sections[0]
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .expect("a table");
    assert!(
        table
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .any(|c| c.row_span > 1),
        "vertical merge lost"
    );
    let text: String = model.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(&p.inlines),
            _ => None,
        })
        .flatten()
        .filter_map(|i| match i {
            Inline::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(text.contains("Phòng Kế toán"), "{text}");
}

#[test]
fn user_text_cannot_inject_typst_code() {
    // Text that would be code in Typst markup stays a string literal.
    let source = typst_source(&fixture("formatters-vi"), &fonts()).unwrap();
    assert!(!source.contains("#read("));
    assert!(source.contains("#\"PHIẾU THU\""), "{source}");
}

#[test]
fn malformed_input_is_an_error_not_a_panic() {
    let fonts = fonts();
    assert!(matches!(
        convert(b"not a zip", &fonts, BEST_EFFORT),
        Err(Error::Package(_))
    ));
    assert!(matches!(
        convert(
            &fixture("invoice-basic"),
            &Arc::new(FontSet::from_data([])),
            BEST_EFFORT
        ),
        Err(Error::NoFonts)
    ));
}

#[test]
fn cell_borders_override_the_table_per_side() {
    let body = r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single"/><w:left w:val="single"/><w:bottom w:val="single"/><w:right w:val="single"/><w:insideH w:val="single"/><w:insideV w:val="single"/></w:tblBorders><w:tblInd w:w="-720" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcBorders><w:top w:val="nil"/><w:left w:val="nil"/><w:bottom w:val="nil"/><w:right w:val="nil"/></w:tcBorders></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    assert!(source.contains("#pad(left: -36pt)"), "{source}");
    assert!(
        source.contains("stroke: (top: none, left: none, bottom: none, right: none)"),
        "{source}"
    );
    assert!(
        source.contains("stroke: (top: 0.5pt + black, left: 0.5pt + black, bottom: 0.5pt + black, right: 0.5pt + black)"),
        "{source}"
    );
}

#[test]
fn paragraph_borders_and_shading_share_one_frame() {
    let border = |side: &str, color: &str| {
        format!(r#"<w:{side} w:val="single" w:sz="8" w:space="4" w:color="{color}"/>"#)
    };
    let ppr = format!(
        r#"<w:pPr><w:pBdr>{}{}{}{}{}</w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="D9D9D9"/><w:spacing w:after="120"/></w:pPr>"#,
        border("top", "000000"),
        border("left", "000000"),
        border("bottom", "000000"),
        border("right", "000000"),
        border("between", "C00000"),
    );
    let body = format!(
        r#"<w:p>{ppr}<w:r><w:t>First</w:t></w:r></w:p><w:p>{ppr}<w:r><w:t>Second</w:t></w:r></w:p><w:p><w:pPr><w:pBdr><w:bottom w:val="double" w:sz="4" w:space="1" w:color="auto"/></w:pBdr></w:pPr><w:r><w:t>Heading</w:t></w:r></w:p>"#
    );
    let docx = docx_with_body(&body);
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    let source = typst_source(&docx, &fonts()).unwrap();
    // The pair: one grey frame, the red line between them, the gap painted.
    assert_eq!(
        source.matches(r##"fill: rgb("#D9D9D9")"##).count(),
        2,
        "{source}"
    );
    assert_eq!(
        source.matches(r##"top: (paint: rgb("#C00000")"##).count(),
        1,
        "{source}"
    );
    assert!(
        source.contains("bottom: 6pt)"),
        "gap inside the frame: {source}"
    );
    assert_eq!(source.matches("#v(6pt, weak: true)").count(), 1, "{source}");
    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    assert!(
        rendered.approximations.contains(&"double-borders"),
        "{:?}",
        rendered.approximations
    );
}

#[test]
fn lone_lines_are_allowed_unless_widow_control_is_on() {
    let body = r#"<w:p><w:r><w:t>Default</w:t></w:r></w:p><w:p><w:pPr><w:widowControl/><w:keepLines/></w:pPr><w:r><w:t>Guarded</w:t></w:r></w:p><w:p><w:pPr><w:widowControl w:val="0"/></w:pPr><w:r><w:t>Off</w:t></w:r></w:p>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    let paragraphs: Vec<&str> = source
        .lines()
        .filter(|l| l.starts_with("#block("))
        .collect();
    assert_eq!(paragraphs.len(), 3, "{source}");
    // The property is off unless turned on: Typst's own guard is lifted.
    assert!(paragraphs[0].contains("costs: (widow: 0%, orphan: 0%)"));
    assert!(paragraphs[0].contains("breakable: true"));
    assert!(!paragraphs[1].contains("costs:"));
    assert!(paragraphs[1].contains("breakable: false"));
    assert!(paragraphs[2].contains("costs: (widow: 0%, orphan: 0%)"));
}

#[test]
fn sections_change_the_page_and_inherit_headers() {
    let r = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let portrait = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567"/>"#;
    let landscape = r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567"/>"#;
    let body = format!(
        r#"<w:p><w:r><w:t>Portrait</w:t></w:r></w:p>
<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdH" {r}/>{portrait}</w:sectPr></w:pPr></w:p>
<w:p><w:r><w:t>Still the same page</w:t></w:r></w:p>
<w:p><w:pPr><w:sectPr><w:type w:val="continuous"/>{portrait}</w:sectPr></w:pPr></w:p>
<w:p><w:r><w:t>Landscape</w:t></w:r></w:p>
<w:sectPr><w:pgNumType w:start="5"/>{landscape}</w:sectPr>"#
    );
    let mut package =
        docgen_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    package
        .set_part(
            "word/header9.xml",
            format!(r#"<w:hdr {w}><w:p><w:r><w:t>Head</w:t></w:r></w:p></w:hdr>"#).into_bytes(),
        )
        .unwrap();
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
    package
        .add_relationship("word/document.xml", "rIdH", rel, "header9.xml")
        .unwrap();
    let docx = package.write().unwrap();

    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    assert_eq!(model.sections.len(), 3);
    // Sections that name no header keep the one before.
    assert!(model.sections.iter().all(|s| s.headers.default.is_some()));
    assert_eq!(model.sections[2].page.width, 16838.0 / 20.0);
    assert_eq!(model.sections[2].page.number_start, Some(5));

    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    // The continuous break changes nothing: two pages, not three.
    assert_eq!(rendered.pages, 2, "{}", rendered.source);
    assert!(rendered.source.contains("#counter(page).update(5)"));
    assert_eq!(rendered.source.matches("#set page(width:").count(), 2);
}

#[test]
fn endnotes_are_numbered_and_printed_at_the_end() {
    let reference = |id: u32| {
        format!(
            r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:endnoteReference w:id="{id}"/></w:r>"#
        )
    };
    let body = format!(
        r#"<w:p><w:r><w:t>First claim</w:t></w:r>{}</w:p><w:p><w:r><w:t>Second claim</w:t></w:r>{}</w:p>"#,
        reference(2),
        reference(3)
    );
    let mut package =
        docgen_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
    let note = |id: u32, text: &str| {
        format!(
            r#"<w:endnote w:id="{id}"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:endnoteRef/></w:r><w:r><w:t xml:space="preserve"> {text}</w:t></w:r></w:p></w:endnote>"#
        )
    };
    package
        .set_part(
            "word/endnotes.xml",
            format!(
                r#"<w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:endnote w:type="separator" w:id="-1"><w:p/></w:endnote>{}{}</w:endnotes>"#,
                note(2, "Source one."),
                note(3, "Source two.")
            )
            .into_bytes(),
        )
        .unwrap();
    let docx = package.write().unwrap();

    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    assert_eq!(model.endnotes.len(), 2);
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    // Word's default endnote numbers: i, ii; each note repeats its number.
    assert_eq!(source.matches(r#"#"i""#).count(), 2, "{source}");
    assert_eq!(source.matches(r#"#"ii""#).count(), 2, "{source}");
    let rule = source.find("#line(length: 144pt").unwrap();
    assert!(source.find("Second claim").unwrap() < rule);
    assert!(rule < source.find("Source one.").unwrap());
}

#[test]
fn columns_follow_their_section() {
    let page = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567"/>"#;
    let body = format!(
        r#"<w:p><w:r><w:t>Title</w:t></w:r></w:p>
<w:p><w:pPr><w:sectPr>{page}</w:sectPr></w:pPr></w:p>
<w:p><w:r><w:t>Left</w:t></w:r><w:r><w:br w:type="column"/></w:r><w:r><w:t>Right</w:t></w:r></w:p>
<w:p><w:pPr><w:sectPr><w:type w:val="continuous"/><w:cols w:num="2" w:space="567"/>{page}</w:sectPr></w:pPr></w:p>
<w:p><w:r><w:t>Three</w:t></w:r></w:p>
<w:sectPr><w:cols w:num="3" w:space="360"/>{page}</w:sectPr>"#
    );
    let docx = docx_with_body(&body);
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    let counts: Vec<usize> = model.sections.iter().map(|s| s.columns.count).collect();
    assert_eq!(counts, [1, 2, 3]);
    assert!(model.sections[1].blocks.contains(&Block::ColumnBreak));

    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    let source = &rendered.source;
    // The continuous two-column section stays on the title's page.
    assert!(source.contains("#columns(2, gutter: 28.35pt)["), "{source}");
    assert!(source.contains("#colbreak()"), "{source}");
    // The last one starts a page with three columns.
    assert!(source.contains("columns: 3)"), "{source}");
    assert!(source.contains("#set columns(gutter: 18pt)"), "{source}");
    assert_eq!(rendered.pages, 2);
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );

    // Unequal columns that do not list a width for each column are
    // outside the subset.
    let unequal = docx_with_body(&format!(
        r#"<w:p/><w:sectPr><w:cols w:num="2" w:equalWidth="0"><w:col w:w="3000"/></w:cols>{page}</w:sectPr>"#
    ));
    assert!(
        read_model(&unequal)
            .unwrap()
            .unsupported
            .contains("unequal-columns")
    );
}

/// A one-section body in columns of 150pt and 300pt, 30pt apart.
fn unequal_columns(blocks: &str) -> Vec<u8> {
    docx_with_body(&format!(
        r#"{blocks}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:bottom="1134" w:left="1134" w:right="1134"/><w:cols w:num="2" w:equalWidth="0"><w:col w:w="3000" w:space="600"/><w:col w:w="6000"/></w:cols></w:sectPr>"#
    ))
}

#[test]
fn unequal_columns_are_a_grid_of_their_widths() {
    let docx = unequal_columns(
        r#"<w:p><w:r><w:t>Narrow</w:t></w:r></w:p><w:p><w:r><w:br w:type="column"/><w:t>Wide</w:t></w:r></w:p>"#,
    );
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    assert_eq!(
        model.sections[0].columns.unequal,
        [(150.0, 30.0), (300.0, 0.0)]
    );
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    assert!(
        source.contains("#grid(columns: (150pt, 300pt,), column-gutter: (30pt,),"),
        "{source}"
    );
    // The page itself has one column; each grid cell holds one column.
    assert!(source.contains("columns: 1)"), "{source}");
    let narrow = source.find("Narrow").unwrap();
    let wide = source.find("Wide").unwrap();
    assert!(source[narrow..wide].contains("],\n["), "{source}");
    assert_eq!(rendered.pages, 1);
}

#[test]
fn unequal_columns_that_overflow_the_page_leave_the_subset() {
    let line = "<w:p><w:r><w:t>Line</w:t></w:r></w:p>".repeat(120);
    let docx = unequal_columns(&line);
    let error = convert(&docx, &fonts(), Options::default()).unwrap_err();
    assert!(
        matches!(&error, Error::Unsupported(f) if f == &["unequal-columns"]),
        "{error:?}"
    );
    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    assert!(rendered.unsupported.contains("unequal-columns"));

    // So does a column break out of the last column.
    let breaks = r#"<w:p><w:r><w:t>A</w:t><w:br w:type="column"/><w:t>B</w:t><w:br w:type="column"/><w:t>C</w:t></w:r></w:p>"#;
    let model = read_model(&unequal_columns(breaks)).unwrap();
    assert!(model.unsupported.is_empty());
    let error = convert(&unequal_columns(breaks), &fonts(), Options::default()).unwrap_err();
    assert!(matches!(error, Error::Unsupported(_)), "{error:?}");
}

#[test]
fn tab_stops_align_text_with_leaders() {
    let body = r#"<w:p><w:pPr><w:tabs><w:tab w:val="center" w:pos="2400"/><w:tab w:val="right" w:leader="dot" w:pos="9638"/></w:tabs></w:pPr>
<w:r><w:t>Name</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>Middle</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>End</w:t></w:r></w:p>
<w:p><w:r><w:t>Plain</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>default stop</w:t></w:r></w:p>"#;
    let docx = docx_with_body(body);
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    let rendered = convert(&docx, &fonts(), strict).unwrap();
    let source = &rendered.source;
    assert!(
        source.contains(r#"let stops = ((120pt, "center", none), (481.9pt, "right", "."))"#),
        "{source}"
    );
    assert!(source.contains("let stops = ()"), "{source}");
    // Each tab may move to the next line when its stop is past the end;
    // the pen follows wrapped text up to the line end (page width less
    // 90pt margins).
    assert_eq!(source.matches("docgen-tab(pen, w, stops, 36pt)").count(), 6);
    assert_eq!(source.matches("let end = 415.3pt").count(), 2, "{source}");
    assert!(
        source.contains("pen = docgen-pen(pen + a, s, left, end)"),
        "{source}"
    );
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );
}

#[test]
fn paragraph_stops_merge_with_style_stops() {
    use docgen_typst::model::{TabKind, TabLeader, TabStop, merge_tabs};
    let stop = |position, kind| TabStop {
        position,
        kind,
        leader: TabLeader::None,
    };
    let style = [stop(36.0, TabKind::Left), stop(200.0, TabKind::Right)];
    let paragraph = [stop(36.0, TabKind::Clear), stop(100.0, TabKind::Center)];
    let merged = merge_tabs(Some(&style), Some(&paragraph)).unwrap();
    let kinds: Vec<_> = merged.iter().map(|s| (s.position, s.kind)).collect();
    assert_eq!(
        kinds,
        [
            (36.0, TabKind::Clear),
            (100.0, TabKind::Center),
            (200.0, TabKind::Right)
        ]
    );
}

#[test]
fn text_wraps_beside_a_floating_picture() {
    let picture = |wrap: &str, horizontal: &str| {
        format!(
            r#"<w:r><w:drawing><wp:anchor distB="76200" distL="114300" distR="114300"><wp:positionH relativeFrom="column">{horizontal}</wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1270000" cy="1016000"/>{wrap}<a:graphic><a:graphicData><a:blip r:embed="rIdMedia1"/></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
        )
    };
    let text = "Words beside the picture go on below it. ".repeat(12);
    let body = format!(
        r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr>{}<w:r><w:t>{text}</w:t></w:r></w:p>
<w:p><w:r><w:t>Second paragraph.</w:t></w:r></w:p>
<w:p>{}<w:r><w:t>Below a picture.</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p>{}<w:r><w:t>In a cell.</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        picture(
            r#"<wp:wrapSquare wrapText="bothSides"/>"#,
            "<wp:align>right</wp:align>"
        ),
        picture("<wp:wrapTopAndBottom/>", "<wp:align>center</wp:align>"),
        picture(
            r#"<wp:wrapSquare wrapText="bothSides"/>"#,
            "<wp:posOffset>0</wp:posOffset>"
        ),
    );
    let docx = docx_from("images", &body);
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);

    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    let source = &rendered.source;
    // 100pt picture at the right edge with a 9pt gap on its left.
    assert_eq!(
        source.matches("#docgen-wrap(\"right\", 109pt,").count(),
        1,
        "{source}"
    );
    // The second paragraph may run beside it too; the third has a picture
    // of its own, placed in a block above its text.
    assert!(source.contains("Second paragraph."), "{source}");
    assert!(source.contains("#linebreak(justify: true)"), "{source}");
    assert!(
        source
            .contains("#block(width: 100%, height: 86pt)[#place(top + left, dx: 157.65pt, dy: 0pt"),
        "{source}"
    );
    // In a cell the picture is drawn over the text, so strict mode refuses.
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );
    assert!(rendered.unsupported.contains("text-wrap"));
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    assert!(matches!(
        convert(&docx, &fonts(), strict),
        Err(Error::Unsupported(_))
    ));
    assert_eq!(rendered.pages, 1);
}

#[test]
fn frames_are_grouped_and_placed() {
    let frame = |attrs: &str, text: &str| {
        format!(r#"<w:p><w:pPr><w:framePr {attrs}/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
    };
    let side =
        r#"w:w="2400" w:wrap="around" w:vAnchor="text" w:hAnchor="margin" w:x="0" w:hSpace="180""#;
    let body = [
        r#"<w:p><w:pPr><w:framePr w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/></w:pPr><w:r><w:rPr><w:sz w:val="72"/></w:rPr><w:t>D</w:t></w:r></w:p>"#.to_string(),
        "<w:p><w:r><w:t>rop cap text.</w:t></w:r></w:p>".to_string(),
        frame(side, "Frame one."),
        frame(side, "Frame two."),
        "<w:p><w:r><w:t>Beside.</w:t></w:r></w:p>".to_string(),
        frame(r#"w:w="2000" w:wrap="none" w:vAnchor="page" w:hAnchor="page" w:x="8000" w:y="400""#, "Over."),
        frame(r#"w:wrap="auto""#, "Plain."),
        frame(r#"w:w="2000" w:wrap="around" w:vAnchor="page" w:y="400""#, "Page frame."),
    ]
    .concat();
    let docx = docx_with_body(&body);
    let model = read_model(&docx).unwrap();
    let frames: Vec<usize> = model.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Frame(f) => Some(f.blocks.len()),
            _ => None,
        })
        .collect();
    // Drop cap, two paragraphs in one frame, the overlay, the page frame;
    // the frame that states only its wrapping is a plain paragraph.
    assert_eq!(frames, [1, 2, 1, 1]);

    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    let source = &rendered.source;
    // The drop cap and the side frame each start a wrap.
    assert_eq!(source.matches("#docgen-wrap(").count(), 2, "{source}");
    assert!(source.contains("#docgen-wrap(\"left\", auto,"), "{source}");
    assert!(source.contains("#docgen-wrap(\"left\", 129pt,"), "{source}");
    assert!(
        source.contains("height: 0pt, sticky: true)[#context place("),
        "{source}"
    );
    // A frame placed from the page that text should run beside is not
    // laid out: strict mode refuses the document.
    assert!(rendered.unsupported.contains("frames"));
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    assert!(matches!(
        convert(&docx, &fonts(), strict),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn a_word_wider_than_the_page_breaks_at_the_line_edge() {
    let dots = ".".repeat(600);
    let docx = docx_with_body(&format!("<w:p><w:r><w:t>{dots}</w:t></w:r></w:p>"));
    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    // Mandatory breaks split it into lines no wider than the column.
    let breaks = rendered.source.matches('\u{2028}').count();
    assert!(breaks >= 2, "{}", rendered.source);
}

#[test]
fn a_paragraph_without_text_takes_its_tallest_run() {
    let docx = docx_with_body(
        r#"<w:p><w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:pPr><w:r><w:rPr><w:sz w:val="48"/></w:rPr><w:tab/></w:r></w:p><w:p><w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:pPr><w:r><w:rPr><w:sz w:val="48"/></w:rPr></w:r></w:p>"#,
    );
    let source = typst_source(&docx, &fonts()).unwrap();
    let edges: Vec<f64> = source
        .match_indices("top-edge: ")
        .filter_map(|(i, _)| source[i + 10..].split("pt").next()?.parse().ok())
        .collect();
    // The 24pt run with a tab sizes the first line; the empty run does not.
    assert_eq!(edges.len(), 2, "{source}");
    assert!(edges[0] > 2.0 * edges[1], "{edges:?}");
}

#[test]
fn rows_that_cannot_split_stay_whole_and_borders_take_room() {
    let docx = docx_with_body(
        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:cantSplit/></w:trPr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    );
    let source = typst_source(&docx, &fonts()).unwrap();
    assert_eq!(
        source.matches("top, breakable: false").count(),
        1,
        "{source}"
    );
    // Each row's top border, and the table's bottom one, add to the inset.
    assert_eq!(source.matches("inset: (top: 0.5pt").count(), 2, "{source}");
    assert!(source.contains("bottom: 0.5pt, right"), "{source}");
}

#[test]
fn spaces_ending_a_paragraph_do_not_wrap_its_line() {
    let docx = docx_with_body(r#"<w:p><w:r><w:t xml:space="preserve">Word   </w:t></w:r></w:p>"#);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains(r#"#"Word""#), "{source}");
}

#[test]
fn a_footer_taller_than_its_margin_pushes_the_text_up() {
    let mut package =
        docgen_ooxml::Package::read(&fixture("invoice-basic"), &Default::default()).unwrap();
    let main = package.main_document().unwrap();
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let body = format!(
        r#"<w:document xmlns:w="{w}" xmlns:r="{r}"><w:body><w:p><w:r><w:t>Body</w:t></w:r></w:p><w:sectPr><w:footerReference w:type="default" r:id="rIdF"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:bottom="567" w:left="1134" w:right="1134" w:header="0" w:footer="0"/></w:sectPr></w:body></w:document>"#
    );
    package.set_part(&main, body.into_bytes()).unwrap();
    let footer = format!(
        r#"<w:ftr xmlns:w="{w}"><w:p><w:pPr><w:rPr><w:sz w:val="28"/></w:rPr></w:pPr><w:r><w:rPr><w:sz w:val="28"/></w:rPr><w:t>1</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:sz w:val="28"/></w:rPr></w:pPr></w:p></w:ftr>"#
    );
    package
        .set_part("word/footer9.xml", footer.into_bytes())
        .unwrap();
    package
        .add_relationship(
            &main,
            "rIdF",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer",
            "footer9.xml",
        )
        .unwrap();
    let docx = package.write().unwrap();
    let source = typst_source(&docx, &fonts()).unwrap();
    // Two 14pt lines (~32pt) are taller than the 28.35pt bottom margin.
    let bottom: f64 = source
        .split("bottom: ")
        .nth(1)
        .and_then(|s| s.split("pt").next())
        .and_then(|v| v.parse().ok())
        .unwrap();
    assert!(bottom > 30.0, "{source}");
}

/// A tiny EMF: a red rectangle.
fn tiny_emf() -> Vec<u8> {
    let mut out = Vec::new();
    let record = |out: &mut Vec<u8>, kind: u32, body: &[u32]| {
        out.extend(kind.to_le_bytes());
        out.extend((8 + 4 * body.len() as u32).to_le_bytes());
        for value in body {
            out.extend(value.to_le_bytes());
        }
    };
    // Header: bounds, frame (0.01 mm), " EMF", version, size, records,
    // handles, reserved, description, palette, device px, device mm.
    let header = [
        0,
        0,
        99,
        49,
        0,
        0,
        2646,
        1323,
        0x464D_4520,
        0x10000,
        0,
        5,
        2,
        0,
        0,
        0,
        0,
        1000,
        500,
        265,
        132,
    ];
    record(&mut out, 1, &header);
    record(&mut out, 39, &[1, 0, 0x0000_00FF, 0]);
    record(&mut out, 37, &[1]);
    record(&mut out, 43, &[10, 10, 90, 40]);
    record(&mut out, 14, &[0, 16, 20]);
    let size = out.len() as u32;
    out[48..52].copy_from_slice(&size.to_le_bytes());
    out
}

/// A tiny WMF: a blue rectangle.
fn tiny_wmf() -> Vec<u8> {
    let records: [&[u16]; 6] = [
        &[0x020B, 0, 0],
        &[0x020C, 50, 100],
        &[0x02FC, 0, 0, 0x00FF, 0],
        &[0x012D, 0],
        &[0x041B, 40, 90, 10, 10],
        &[0x0000],
    ];
    let mut words: Vec<u16> = Vec::new();
    for record in records {
        let size = record.len() as u32 + 2;
        words.extend([size as u16, (size >> 16) as u16]);
        words.extend(record);
    }
    let total = words.len() as u32 + 9;
    let mut out: Vec<u16> = vec![1, 9, 0x0300, total as u16, (total >> 16) as u16, 1, 7, 0, 0];
    out.extend(words);
    out.into_iter().flat_map(u16::to_le_bytes).collect()
}

/// A package with `body` and the media files `(relationship id, name, bytes)`.
fn docx_with_media(body: &str, media: &[(&str, &str, Vec<u8>)]) -> Vec<u8> {
    let mut package =
        docgen_ooxml::Package::read(&docx_with_body(body), &Default::default()).unwrap();
    for (id, name, bytes) in media {
        package
            .set_part(&format!("word/media/{name}"), bytes.clone())
            .unwrap();
        package
            .add_relationship(
                "word/document.xml",
                id,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
                &format!("media/{name}"),
            )
            .unwrap();
    }
    package.write().unwrap()
}

const VML: &str =
    r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;

#[test]
fn metafile_pictures_are_drawn_as_svg() {
    let body = format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><a:graphic><a:graphicData><a:blip r:embed="rIdE"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r><w:r><w:pict {VML}><v:shapetype id="t75"/><v:shape style="width:100pt;height:50pt"><v:imagedata r:id="rIdW" o:title=""/></v:shape></w:pict></w:r><w:r><w:object {VML}><v:shape style="width:2in;height:1in" o:ole=""><v:imagedata r:id="rIdW"/></v:shape></w:object></w:r></w:p>"#
    );
    let docx = docx_with_media(
        &body,
        &[("rIdE", "a.emf", tiny_emf()), ("rIdW", "b.wmf", tiny_wmf())],
    );
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    // One SVG per part, shared by the two pictures of the WMF.
    assert_eq!(model.files.len(), 2, "{:?}", model.files.keys());
    for (path, svg) in &model.files {
        assert!(path.ends_with(".svg"), "{path}");
        let svg = String::from_utf8_lossy(svg);
        // The rectangle is drawn in its colour (red EMF, blue WMF).
        assert!(svg.contains("#ff0000") || svg.contains("#0000ff"), "{svg}");
    }
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains("width: 144pt, height: 72pt"), "{source}");
    convert(&docx, &fonts(), Options::default()).unwrap();
}

#[test]
fn unreadable_metafiles_and_floating_vml_are_outside_the_subset() {
    let mut broken = tiny_emf();
    broken.truncate(60);
    let body = format!(
        r#"<w:p><w:r><w:pict {VML}><v:shape style="width:10pt;height:10pt"><v:imagedata r:id="rIdE"/></v:shape></w:pict></w:r></w:p>"#
    );
    let docx = docx_with_media(&body, &[("rIdE", "a.emf", broken)]);
    let error = convert(&docx, &fonts(), Options::default()).unwrap_err();
    assert!(
        matches!(&error, Error::Unsupported(f) if f.contains(&"images")),
        "{error:?}"
    );

    let body = format!(
        r#"<w:p><w:r><w:pict {VML}><v:shape style="position:absolute;width:10pt;height:10pt"><v:imagedata r:id="rIdE"/></v:shape></w:pict></w:r></w:p>"#
    );
    let docx = docx_with_media(&body, &[("rIdE", "a.emf", tiny_emf())]);
    let error = convert(&docx, &fonts(), Options::default()).unwrap_err();
    assert!(
        matches!(&error, Error::Unsupported(f) if f.contains(&"shapes")),
        "{error:?}"
    );
}

#[test]
fn lines_between_columns_are_drawn_on_the_page_background() {
    let page = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:bottom="1134" w:left="1134" w:right="1134"/>"#;
    let text = "<w:p><w:r><w:t>Text</w:t></w:r></w:p>".repeat(80);
    let body = format!(
        r#"{text}<w:p><w:pPr><w:sectPr><w:cols w:num="3" w:space="425" w:sep="1"/>{page}</w:sectPr></w:pPr></w:p><w:p><w:r><w:t>A</w:t><w:br w:type="column"/><w:t>B</w:t></w:r></w:p><w:sectPr><w:cols w:num="2" w:sep="1" w:equalWidth="0"><w:col w:w="3000" w:space="600"/><w:col w:w="6000"/></w:cols>{page}</w:sectPr>"#
    );
    let docx = docx_with_body(&body);
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    assert!(source.contains("#set page(background: context"), "{source}");
    // Three equal columns of 146.47pt, 21.25pt apart, from a 56.7pt
    // margin: lines mid-gap at 213.79pt and 381.51pt; between the unequal
    // ones at 56.7 + 150 + 15.
    assert!(
        source.contains("<docgen-sep-end-0>, (213.79pt, 381.51pt,)"),
        "{source}"
    );
    assert!(
        source.contains("<docgen-sep-end-1>, (221.7pt,)"),
        "{source}"
    );
    assert!(
        source.contains("#metadata(none) <docgen-sep-start-1>"),
        "{source}"
    );
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );
}

/// A title, a continuous section in two columns, then one column again.
fn columns_between_continuous_breaks(paragraphs: usize) -> Vec<u8> {
    let page = r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:bottom="1134" w:left="1134" w:right="1134"/>"#;
    let text = "<w:p><w:r><w:t>Some words to fill the columns of this section.</w:t></w:r></w:p>"
        .repeat(paragraphs);
    docx_with_body(&format!(
        r#"<w:p><w:r><w:t>Title</w:t></w:r></w:p><w:p><w:pPr><w:sectPr>{page}</w:sectPr></w:pPr></w:p>{text}<w:p><w:pPr><w:sectPr><w:type w:val="continuous"/><w:cols w:num="2" w:space="567"/>{page}</w:sectPr></w:pPr></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p><w:sectPr><w:type w:val="continuous"/>{page}</w:sectPr>"#
    ))
}

#[test]
fn columns_before_a_continuous_break_are_balanced() {
    let docx = columns_between_continuous_breaks(9);
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    let source = &rendered.source;
    assert!(source.contains("#let docgen-balance("), "{source}");
    assert!(
        source.contains("#docgen-balance(2, 28.35pt, 481.9pt, 785.2pt)["),
        "{source}"
    );
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );

    // Balanced on its page, which the text after the columns shares.
    assert_eq!(rendered.pages, 1);
}

#[test]
fn columns_taller_than_their_page_are_not_balanced() {
    let docx = columns_between_continuous_breaks(300);
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    assert!(rendered.pages > 1);
    assert!(
        rendered.approximations.contains("column-balance"),
        "{:?}",
        rendered.approximations
    );
}

#[test]
fn subset_gaps_are_found_without_layout_and_described() {
    let body = r#"<w:p><w:r><w:sym w:font="Wingdings" w:char="F0FC"/><w:t>Done</w:t></w:r></w:p>"#;
    let gaps = docgen_typst::subset_gaps(&docx_with_body(body), &fonts()).unwrap();
    assert_eq!(gaps.into_iter().collect::<Vec<_>>(), ["symbols"]);
    let clean = docx_with_body("<w:p><w:r><w:t>Plain</w:t></w:r></w:p>");
    assert!(
        docgen_typst::subset_gaps(&clean, &fonts())
            .unwrap()
            .is_empty()
    );
    // Every feature the backend reports has a description.
    let source = [
        include_str!("../src/parse/mod.rs"),
        include_str!("../src/parse/media.rs"),
        include_str!("../src/parse/table.rs"),
        include_str!("../src/parse/frames.rs"),
        include_str!("../src/typst_gen/mod.rs"),
        include_str!("../src/typst_gen/columns.rs"),
        include_str!("../src/typst_gen/frames.rs"),
        include_str!("../src/typst_gen/wrap.rs"),
        include_str!("../src/typst_gen/table.rs"),
        include_str!("../src/lib.rs"),
    ]
    .concat();
    let mut checked = 0;
    for chunk in source.split("unsupported.insert(\"").skip(1) {
        let feature = &chunk[..chunk.find('"').unwrap()];
        assert_ne!(
            docgen_typst::describe(feature),
            docgen_typst::describe("?"),
            "{feature}"
        );
        checked += 1;
    }
    assert!(checked >= 10, "{checked}");
}

#[test]
fn centred_and_right_aligned_first_lines_keep_their_indent() {
    // Typst indents the first line of start-aligned text only; Word centres
    // the first line in what is left after the indent (4253 twips).
    let body = r#"<w:p><w:pPr><w:ind w:firstLine="4253"/><w:jc w:val="center"/></w:pPr><w:r><w:t>Centred</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLine="4253"/><w:jc w:val="right"/></w:pPr><w:r><w:t>Right</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLine="4253"/></w:pPr><w:r><w:t>Left</w:t></w:r></w:p>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    let paragraphs: Vec<&str> = source
        .lines()
        .filter(|l| l.starts_with("#block("))
        .collect();
    assert_eq!(paragraphs.len(), 3, "{source}");
    for centred_or_right in &paragraphs[..2] {
        assert!(
            centred_or_right.contains("first-line-indent: (amount: 0pt")
                && centred_or_right.contains("#par[#h(212.65pt)"),
            "{centred_or_right}"
        );
    }
    assert!(paragraphs[2].contains("first-line-indent: (amount: 212.65pt"));
    assert!(!paragraphs[2].contains("#h(212.65pt)"));
}

#[test]
fn nothing_after_a_page_break_takes_no_line() {
    // Word 2016 lays out no line for the empty rest of a paragraph after a
    // page break; a paragraph with pageBreakBefore keeps its line.
    let body = r#"<w:p><w:r><w:t>One</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Two</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Three</w:t></w:r><w:r><w:br w:type="page"/></w:r><w:r><w:t>Four</w:t></w:r></w:p><w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>"#;
    let document = read_model(&docx_with_body(body)).unwrap();
    let blocks: Vec<String> = document.sections[0]
        .blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph(p) => format!("p{}", p.inlines.len()),
            Block::PageBreak => "break".to_string(),
            _ => "other".to_string(),
        })
        .collect();
    assert_eq!(
        blocks,
        [
            "p1", "break", "p1", "break", "p1", "break", "p1", "break", "p0"
        ],
        "{blocks:?}"
    );
}
