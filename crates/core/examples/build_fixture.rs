//! Dev tool: `cargo run -p docgen-core --example build_fixture -- fixtures/<case> ...`
//! Packs `src/document.xml` (and optional `src/header1.xml`, `src/footer1.xml`,
//! `src/comments.xml`, `src/numbering.xml`) of a fixture into a minimal `template.docx`. The document
//! refers to them with relationship IDs `rIdHeader1`, `rIdFooter1`.

use std::io::{Cursor, Write};
use std::path::Path;
use std::process::ExitCode;

use zip::write::SimpleFileOptions;
use zip::{DateTime, ZipWriter};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WML: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

/// (file in `src/`, relationship ID, relationship type, content type suffix)
const OPTIONAL_PARTS: &[(&str, &str, &str, &str)] = &[
    ("header1.xml", "rIdHeader1", "header", "header+xml"),
    ("footer1.xml", "rIdFooter1", "footer", "footer+xml"),
    ("comments.xml", "rIdComments", "comments", "comments+xml"),
    (
        "numbering.xml",
        "rIdNumbering",
        "numbering",
        "numbering+xml",
    ),
];

fn main() -> ExitCode {
    let mut failed = false;
    for dir in std::env::args().skip(1) {
        if let Err(message) = build(Path::new(&dir)) {
            eprintln!("{dir}: {message}");
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn build(dir: &Path) -> Result<(), String> {
    let read = |name: &str| std::fs::read(dir.join("src").join(name)).ok();
    let document = read("document.xml").ok_or("missing src/document.xml")?;
    let mut overrides = format!(
        r#"<Override PartName="/word/document.xml" ContentType="{WML}.document.main+xml"/>"#
    );
    let mut relationships = String::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (file, id, rel_type, content_type) in OPTIONAL_PARTS {
        if let Some(data) = read(file) {
            overrides.push_str(&format!(
                r#"<Override PartName="/word/{file}" ContentType="{WML}.{content_type}"/>"#
            ));
            relationships.push_str(&format!(
                r#"<Relationship Id="{id}" Type="{REL}/{rel_type}" Target="{file}"/>"#
            ));
            parts.push((format!("word/{file}"), data));
        }
    }
    let mut media: Vec<_> = std::fs::read_dir(dir.join("src/media"))
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    media.sort();
    let mut defaults = String::new();
    for (n, path) in media.iter().enumerate() {
        let file = path
            .file_name()
            .and_then(|f| f.to_str())
            .ok_or("bad media name")?;
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let tag = format!(r#"Extension="{extension}""#);
        if !defaults.contains(&tag) {
            defaults.push_str(&format!(
                r#"<Default {tag} ContentType="image/{extension}"/>"#
            ));
        }
        relationships.push_str(&format!(
            r#"<Relationship Id="rIdMedia{}" Type="{REL}/image" Target="media/{file}"/>"#,
            n + 1
        ));
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        parts.push((format!("word/media/{file}"), data));
    }
    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{defaults}{overrides}</Types>"#
    );
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    let document_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relationships}</Relationships>"#
    );
    let mut entries = vec![
        (
            "[Content_Types].xml".to_string(),
            content_types.into_bytes(),
        ),
        ("_rels/.rels".to_string(), root_rels.into_bytes()),
        ("word/document.xml".to_string(), document),
        (
            "word/_rels/document.xml.rels".to_string(),
            document_rels.into_bytes(),
        ),
    ];
    entries.extend(parts);

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().last_modified_time(DateTime::DEFAULT);
    for (name, data) in entries {
        writer
            .start_file(name, options)
            .map_err(|e| e.to_string())?;
        writer.write_all(&data).map_err(|e| e.to_string())?;
    }
    let bytes = writer.finish().map_err(|e| e.to_string())?.into_inner();
    std::fs::write(dir.join("template.docx"), bytes).map_err(|e| e.to_string())
}
