//! Dev tool: `cargo run -p bloomcast-core --example build_fixture -- fixtures/<case> ...`
//! Packs `src/document.xml` (and optional `src/header1.xml`, `src/footer1.xml`,
//! `src/comments.xml`, `src/numbering.xml`) of a fixture into a minimal `template.docx`. The document
//! refers to them with relationship IDs `rIdHeader1`, `rIdFooter1`. A fixture with
//! `src/package/` (a whole package written by hand, e.g. a spreadsheet) is zipped as
//! is into `template.xlsx`, `template.pptx` or `template.docx`.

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

/// Every file under `root`, as (path relative to `root` with `/`, bytes), sorted.
fn tree(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let name = path
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                files.push((name, std::fs::read(&path).map_err(|e| e.to_string())?));
            }
        }
    }
    files.sort();
    if let Some(at) = files.iter().position(|(n, _)| n == "[Content_Types].xml") {
        let types = files.remove(at);
        files.insert(0, types);
    }
    Ok(files)
}

fn write_zip(path: &Path, entries: Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().last_modified_time(DateTime::DEFAULT);
    for (name, data) in entries {
        writer
            .start_file(name, options)
            .map_err(|e| e.to_string())?;
        writer.write_all(&data).map_err(|e| e.to_string())?;
    }
    let bytes = writer.finish().map_err(|e| e.to_string())?.into_inner();
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

fn build(dir: &Path) -> Result<(), String> {
    // A whole package written by hand (spreadsheets, presentations).
    let package = dir.join("src/package");
    if package.is_dir() {
        let entries = tree(&package)?;
        let extension = if entries.iter().any(|(n, _)| n == "xl/workbook.xml") {
            "xlsx"
        } else if entries.iter().any(|(n, _)| n == "ppt/presentation.xml") {
            "pptx"
        } else {
            "docx"
        };
        return write_zip(&dir.join(format!("template.{extension}")), entries);
    }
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
    write_zip(&dir.join("template.docx"), entries)
}
