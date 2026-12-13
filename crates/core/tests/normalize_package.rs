//! `normalize_package` covers the main document and its headers and footers.

use std::io::{Cursor, Write};

use bloomcast_core::normalize::{Delimiters, normalize_package, template_parts};
use bloomcast_core::ooxml::{Limits, Package};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn package() -> Package {
    let split = "<w:p><w:r><w:t>{{a</w:t></w:r><w:r><w:t>}}</w:t></w:r></w:p>";
    let entries = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#
                .to_string(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
            ),
        ),
        (
            "word/document.xml",
            format!("<w:document {NS}><w:body>{split}</w:body></w:document>"),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/header" Target="header1.xml"/><Relationship Id="rId2" Type="{REL}/footer" Target="footer1.xml"/><Relationship Id="rId3" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        ("word/header1.xml", format!("<w:hdr {NS}>{split}</w:hdr>")),
        ("word/footer1.xml", format!("<w:ftr {NS}><w:p/></w:ftr>")),
        ("word/styles.xml", format!("<w:styles {NS}/>")),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    Package::read(&bytes, &Limits::default()).unwrap()
}

#[test]
fn template_parts_are_document_headers_and_footers() {
    assert_eq!(
        template_parts(&package()).unwrap(),
        ["word/document.xml", "word/header1.xml", "word/footer1.xml"]
    );
}

#[test]
fn normalizes_every_template_part() {
    let parts = normalize_package(&package(), &Delimiters::default()).unwrap();
    let tags: Vec<(&str, usize)> = parts
        .iter()
        .map(|p| (p.part.as_str(), p.spans.len()))
        .collect();
    assert_eq!(
        tags,
        [
            ("word/document.xml", 1),
            ("word/header1.xml", 1),
            ("word/footer1.xml", 0)
        ]
    );
    let header = String::from_utf8(parts[1].xml.clone()).unwrap();
    assert!(
        header.contains("<w:r><w:t>{{a}}</w:t></w:r></w:p>"),
        "{header}"
    );
    assert_eq!(parts[1].spans[0].location.part, "word/header1.xml");
}
