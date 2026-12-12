//! `Engine::compile`: the whole compile pipeline on a DOCX package.

use std::io::{Cursor, Write};

use docgen_core::{CoreError, Engine, Options};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn docx(body: &str, header: &str) -> Vec<u8> {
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
            format!("<w:document {NS}><w:body>{body}</w:body></w:document>"),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/header" Target="header1.xml"/></Relationships>"#
            ),
        ),
        ("word/header1.xml", format!("<w:hdr {NS}>{header}</w:hdr>")),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn compiles_document_and_header_and_keeps_warnings() {
    let body =
        "<w:p><w:r><w:t>{{</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>name}}</w:t></w:r></w:p>";
    let header = "<w:p><w:r><w:t>{{company}}</w:t></w:r></w:p>";
    let compiled = Engine::new(Options::default())
        .compile(&docx(body, header))
        .unwrap();
    let names: Vec<&str> = compiled.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["word/document.xml", "word/header1.xml"]);
    let codes: Vec<&str> = compiled.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["W103"]);
    assert_eq!(compiled.engine_version, docgen_core::ENGINE_VERSION);
}

#[test]
fn compiled_template_round_trips_through_serde() {
    let body = "<w:p><w:r><w:t>{{#each items}}{{name | upper}}{{/each}}</w:t></w:r></w:p>";
    let compiled = Engine::new(Options::default())
        .compile(&docx(body, "<w:p/>"))
        .unwrap();
    let json = serde_json::to_string(&compiled).unwrap();
    let back: docgen_core::CompiledTemplate = serde_json::from_str(&json).unwrap();
    assert_eq!(back, compiled);
}

#[test]
fn template_errors_fail_compilation_with_all_diagnostics() {
    let body = "<w:p><w:r><w:t>{{a |}} {{#if x}}</w:t></w:r></w:p>";
    let err = Engine::new(Options::default())
        .compile(&docx(body, "<w:p/>"))
        .unwrap_err();
    let CoreError::Template(diagnostics) = &err else {
        panic!("{err:?}")
    };
    let codes: Vec<&str> = diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["E001", "E002"]);
    assert_eq!(err.code(), "E001");
}

#[test]
fn custom_formatters_are_accepted() {
    let body = "<w:p><w:r><w:t>{{x | shout}}</w:t></w:r></w:p>";
    assert!(
        Engine::new(Options::default())
            .compile(&docx(body, "<w:p/>"))
            .is_err()
    );
    let options = Options {
        formatters: vec!["shout".into()],
        ..Options::default()
    };
    assert!(Engine::new(options).compile(&docx(body, "<w:p/>")).is_ok());
}

#[test]
fn unreadable_package_is_a_package_error() {
    let err = Engine::new(Options::default())
        .compile(b"not a docx")
        .unwrap_err();
    assert_eq!(err.code(), "E006");
}
