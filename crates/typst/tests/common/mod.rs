//! Helpers shared by the Typst backend tests.

// Each test binary uses a different part of these.
#![allow(dead_code)]

use std::sync::Arc;

use bloomcast_typst::{FontSet, Mode, Options};

pub fn fonts() -> Arc<FontSet> {
    Arc::new(FontSet::from_data(
        typst_assets::fonts().map(|data| data.to_vec()),
    ))
}

pub fn fixture(case: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/{case}/expected.docx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// A fixture package whose body is replaced by `body` (WordprocessingML).
pub fn docx_with_body(body: &str) -> Vec<u8> {
    docx_from("invoice-basic", body)
}

/// A fixture's package with its document body replaced.
pub fn docx_from(case: &str, body: &str) -> Vec<u8> {
    let mut package = bloomcast_ooxml::Package::read(&fixture(case), &Default::default()).unwrap();
    let main = package.main_document().unwrap();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#
    );
    package.set_part(&main, xml.into_bytes()).unwrap();
    package.write().unwrap()
}

pub const BEST_EFFORT: Options = Options {
    mode: Mode::BestEffort,
    pdf_a: false,
    created: None,
    threads: 0,
};

/// A package with `body` and the media files `(relationship id, name, bytes)`.
pub fn docx_with_media(body: &str, media: &[(&str, &str, Vec<u8>)]) -> Vec<u8> {
    let mut package =
        bloomcast_ooxml::Package::read(&docx_with_body(body), &Default::default()).unwrap();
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

/// A package with `body`, whose section takes `header` (WordprocessingML)
/// as its default header.
pub fn docx_with_header(body: &str, header: &str) -> Vec<u8> {
    let body = body.replacen(
        "<w:sectPr>",
        r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/>"#,
        1,
    );
    let mut package =
        bloomcast_ooxml::Package::read(&docx_with_body(&body), &Default::default()).unwrap();
    let xml = format!(
        r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{header}</w:hdr>"#
    );
    package
        .set_part("word/header9.xml", xml.into_bytes())
        .unwrap();
    package
        .add_relationship(
            "word/document.xml",
            "rIdH",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header",
            "header9.xml",
        )
        .unwrap();
    package.write().unwrap()
}
