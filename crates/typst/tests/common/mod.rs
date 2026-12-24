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
    docx_with_stories("invoice-basic", body, &[("header", "default", header)])
}

/// `case`'s package with `body`, whose first section takes these headers and
/// footers: (`header` or `footer`, type, WordprocessingML). Their pictures
/// may use the relationships of the document.
pub fn docx_with_stories(case: &str, body: &str, stories: &[(&str, &str, &str)]) -> Vec<u8> {
    let references: String = stories
        .iter()
        .enumerate()
        .map(|(i, (kind, on, _))| {
            format!(r#"<w:{kind}Reference w:type="{on}" r:id="rIdStory{i}"/>"#)
        })
        .collect();
    let body = body.replacen("<w:sectPr>", &format!("<w:sectPr>{references}"), 1);
    let mut package =
        bloomcast_ooxml::Package::read(&docx_from(case, &body), &Default::default()).unwrap();
    let main = package.main_document().unwrap();
    let relationships = package.relationships_of(&main).unwrap();
    for (i, (kind, _, content)) in stories.iter().enumerate() {
        let part = format!("word/story{i}.xml");
        let root = if *kind == "header" { "hdr" } else { "ftr" };
        let xml = format!(
            r#"<w:{root} xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{content}</w:{root}>"#
        );
        package.set_part(&part, xml.into_bytes()).unwrap();
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        package
            .add_relationship(
                &main,
                &format!("rIdStory{i}"),
                &format!("{rel}/{kind}"),
                &format!("story{i}.xml"),
            )
            .unwrap();
        for picture in relationships
            .iter()
            .filter(|r| r.rel_type.ends_with("/image"))
        {
            let target = picture.target.trim_start_matches("word/");
            package
                .add_relationship(&part, &picture.id, &picture.rel_type, target)
                .unwrap();
        }
    }
    package.write().unwrap()
}
