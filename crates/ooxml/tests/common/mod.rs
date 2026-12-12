//! Helpers that build small OOXML packages in memory for tests.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="PNG" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;

pub const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

pub const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello {{name}}</w:t></w:r></w:p></w:body></w:document>"#;

pub const DOCUMENT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="../word/footer1.xml"/></Relationships>"#;

/// Entries of a minimal but realistic DOCX, in the order Word writes them.
pub fn minimal_docx_entries() -> Vec<(String, Vec<u8>)> {
    vec![
        ("[Content_Types].xml".into(), CONTENT_TYPES.into()),
        ("_rels/.rels".into(), ROOT_RELS.into()),
        ("word/document.xml".into(), DOCUMENT.into()),
        ("word/_rels/document.xml.rels".into(), DOCUMENT_RELS.into()),
        ("word/footer1.xml".into(), b"<w:ftr/>".to_vec()),
        (
            "word/media/image1.png".into(),
            vec![0x89, b'P', b'N', b'G', 1, 2, 3],
        ),
    ]
}

/// Builds a zip from `(name, data)` pairs, deflated, in the given order.
pub fn build_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    build_zip_with(entries, CompressionMethod::Deflated)
}

pub fn build_zip_with(entries: &[(String, Vec<u8>)], method: CompressionMethod) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, data) in entries {
        writer
            .start_file(name.as_str(), options)
            .expect("start file");
        writer.write_all(data).expect("write data");
    }
    writer.finish().expect("finish zip").into_inner()
}

pub fn minimal_docx() -> Vec<u8> {
    build_zip(&minimal_docx_entries())
}

/// Lists `(name, uncompressed bytes)` of a zip in archive order.
pub fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("valid zip");
    (0..archive.len())
        .map(|i| {
            let mut file = archive.by_index(i).expect("entry");
            let name = file.name().expect("utf8 name").into_owned();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut data).expect("read entry");
            (name, data)
        })
        .collect()
}
