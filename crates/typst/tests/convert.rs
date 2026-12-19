//! Typst backend: the pipeline, strict mode, the subset, lists and notes.

mod common;

use std::sync::Arc;

use bloomcast_typst::model::{Block, Inline};
use bloomcast_typst::{Error, FontSet, Mode, Options, convert, read_model, typst_source};
use common::{BEST_EFFORT, docx_with_body, fixture, fonts};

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
        threads: 0,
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
fn subset_gaps_are_found_without_layout_and_described() {
    let body = r#"<w:p><w:r><w:sym w:font="Wingdings" w:char="F0FC"/><w:t>Done</w:t></w:r></w:p>"#;
    let gaps = bloomcast_typst::subset_gaps(&docx_with_body(body), &fonts()).unwrap();
    assert_eq!(gaps.into_iter().collect::<Vec<_>>(), ["symbols"]);
    let clean = docx_with_body("<w:p><w:r><w:t>Plain</w:t></w:r></w:p>");
    assert!(
        bloomcast_typst::subset_gaps(&clean, &fonts())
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
            bloomcast_typst::describe(feature),
            bloomcast_typst::describe("?"),
            "{feature}"
        );
        checked += 1;
    }
    assert!(checked >= 10, "{checked}");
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
    let mut package = bloomcast_ooxml::Package::read(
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
        bloomcast_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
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
