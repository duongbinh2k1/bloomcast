//! Typst backend: pages, sections, headers/footers and columns.

mod common;

use bloomcast_typst::model::Block;
use bloomcast_typst::{Error, Options, convert, read_model, typst_source};
use common::{BEST_EFFORT, docx_with_body, fixture, fonts};

#[test]
fn headers_and_footers_carry_page_numbers() {
    let body = r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r><w:r><w:t>Two</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rIdH" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><w:footerReference w:type="default" r:id="rIdF" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><w:titlePg/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440" w:header="720" w:footer="720"/></w:sectPr>"#;
    let mut package =
        bloomcast_ooxml::Package::read(&docx_with_body(body), &Default::default()).unwrap();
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
        source.contains("if p == locate(<bloomcast-section-0>).page() { none }"),
        "{source}"
    );

    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 2);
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
        bloomcast_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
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
fn a_footer_taller_than_its_margin_pushes_the_text_up() {
    let mut package =
        bloomcast_ooxml::Package::read(&fixture("invoice-basic"), &Default::default()).unwrap();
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
        source.contains("<bloomcast-sep-end-0>, (213.79pt, 381.51pt,)"),
        "{source}"
    );
    assert!(
        source.contains("<bloomcast-sep-end-1>, (221.7pt,)"),
        "{source}"
    );
    assert!(
        source.contains("#metadata(none) <bloomcast-sep-start-1>"),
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
    assert!(source.contains("#let bloomcast-balance("), "{source}");
    assert!(
        source.contains("#bloomcast-balance(2, 28.35pt, 481.9pt, 785.2pt)["),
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
