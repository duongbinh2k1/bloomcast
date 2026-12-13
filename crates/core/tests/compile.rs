//! `Engine::compile`: the whole compile pipeline on a DOCX package.

use std::io::{Cursor, Write};

use bloomcast_core::{CoreError, Engine, Options};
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
    assert_eq!(compiled.engine_version, bloomcast_core::ENGINE_VERSION);
}

#[test]
fn compiled_template_round_trips_through_serde() {
    let body = "<w:p><w:r><w:t>{{#each items}}{{name | upper}}{{/each}}</w:t></w:r></w:p>";
    let compiled = Engine::new(Options::default())
        .compile(&docx(body, "<w:p/>"))
        .unwrap();
    let json = serde_json::to_string(&compiled).unwrap();
    let back: bloomcast_core::CompiledTemplate = serde_json::from_str(&json).unwrap();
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
    let engine = Engine::new(Options::default().with_formatter("shout", |value, args| {
        let text = value
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_uppercase();
        let marks = args.first().and_then(|a| a.as_str()).unwrap_or("!");
        Ok(serde_json::Value::String(format!("{text}{marks}")))
    }));
    let compiled = engine.compile(&docx(body, "<w:p/>")).unwrap();
    let rendered = engine
        .render(&compiled, &serde_json::json!({"x": "hi"}))
        .unwrap();
    let limits = bloomcast_core::ooxml::Limits::default();
    let out = bloomcast_core::ooxml::Package::read(&rendered.document, &limits).unwrap();
    let document = String::from_utf8(out.part("word/document.xml").unwrap().to_vec()).unwrap();
    assert!(document.contains(">HI!</w:t>"), "{document}");
}

#[test]
fn custom_formatter_errors_are_data_warnings() {
    let body = "<w:p><w:r><w:t>{{x | picky}}</w:t></w:r></w:p>";
    let engine = Engine::new(
        Options::default().with_formatter("picky", |_, _| Err("picky wants a list".into())),
    );
    let compiled = engine.compile(&docx(body, "<w:p/>")).unwrap();
    let rendered = engine
        .render(&compiled, &serde_json::json!({"x": "a"}))
        .unwrap();
    let codes: Vec<&str> = rendered.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["W102"]);
    assert!(
        rendered.diagnostics[0]
            .message
            .contains("picky wants a list")
    );
}

#[test]
fn unknown_locale_is_an_invalid_option() {
    let engine = Engine::new(Options {
        locale: "xx-YY".into(),
        ..Options::default()
    });
    let err = engine.compile(&docx("<w:p/>", "<w:p/>")).unwrap_err();
    assert_eq!(err.code(), "E010");
}

#[test]
fn unreadable_package_is_a_package_error() {
    let err = Engine::new(Options::default())
        .compile(b"not a docx")
        .unwrap_err();
    assert_eq!(err.code(), "E006");
}

#[test]
fn renders_end_to_end_and_keeps_other_parts() {
    let template = docx(
        "<w:p><w:r><w:t>Hello {{name}}</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>{{company}}</w:t></w:r></w:p>",
    );
    let engine = Engine::new(Options::default());
    let compiled = engine.compile(&template).unwrap();
    let data = serde_json::json!({"name": "An", "company": "ACME"});
    let rendered = engine.render(&compiled, &data).unwrap();
    assert!(rendered.diagnostics.is_empty());
    let limits = bloomcast_core::ooxml::Limits::default();
    let out = bloomcast_core::ooxml::Package::read(&rendered.document, &limits).unwrap();
    let source = bloomcast_core::ooxml::Package::read(&template, &limits).unwrap();
    let document = String::from_utf8(out.part("word/document.xml").unwrap().to_vec()).unwrap();
    assert!(document.contains(">Hello An</w:t>"), "{document}");
    let header = String::from_utf8(out.part("word/header1.xml").unwrap().to_vec()).unwrap();
    assert!(header.contains(">ACME</w:t>"), "{header}");
    assert_eq!(
        out.part("word/_rels/document.xml.rels"),
        source.part("word/_rels/document.xml.rels")
    );
}

#[test]
fn strict_mode_fails_on_missing_data() {
    let template = docx("<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p>", "");
    let engine = Engine::new(Options {
        strict: true,
        ..Options::default()
    });
    let compiled = engine.compile(&template).unwrap();
    let err = engine
        .render(&compiled, &serde_json::json!({}))
        .unwrap_err();
    assert_eq!(err.code(), "E011");
}

const COMMENTED_BODY: &str = concat!(
    r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Dear {{name}}</w:t></w:r><w:commentRangeEnd w:id="0"/>"#,
    r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r></w:p>"#
);

/// A DOCX whose document has one comment (internal note).
fn docx_with_comment() -> Vec<u8> {
    let entries = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/></Types>"#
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
            format!("<w:document {NS}><w:body>{COMMENTED_BODY}</w:body></w:document>"),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Type="{REL}/comments" Target="comments.xml"/></Relationships>"#
            ),
        ),
        (
            "word/comments.xml",
            format!(
                r#"<w:comments {NS}><w:comment w:id="0" w:author="Reviewer"><w:p><w:r><w:t>Internal: check the fee</w:t></w:r></w:p></w:comment></w:comments>"#
            ),
        ),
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

fn engine_keeping_comments() -> Engine {
    Engine::new(Options {
        strip_comments: false,
        ..Options::default()
    })
}

#[test]
fn comments_kept_in_the_output_give_w104() {
    let compiled = engine_keeping_comments()
        .compile(&docx_with_comment())
        .unwrap();
    let codes: Vec<&str> = compiled.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["W104"]);
    let compiled = Engine::default().compile(&docx_with_comment()).unwrap();
    assert!(compiled.diagnostics.is_empty(), "stripped by default");
}

#[test]
fn comments_are_stripped_by_default() {
    let engine = Engine::default();
    let compiled = engine.compile(&docx_with_comment()).unwrap();
    let rendered = engine
        .render(&compiled, &serde_json::json!({"name": "An"}))
        .unwrap();
    let limits = bloomcast_core::ooxml::Limits::default();
    let out = bloomcast_core::ooxml::Package::read(&rendered.document, &limits).unwrap();
    assert!(out.part("word/comments.xml").is_none());
    assert!(
        out.relationships_of("word/document.xml")
            .unwrap()
            .is_empty()
    );
    let types = String::from_utf8(out.part("[Content_Types].xml").unwrap().to_vec()).unwrap();
    assert!(!types.contains("comments"), "{types}");
    let document = String::from_utf8(out.part("word/document.xml").unwrap().to_vec()).unwrap();
    assert!(!document.contains("comment"), "{document}");
    assert!(document.contains(">Dear An</w:t>"), "{document}");
}

#[test]
fn comments_can_be_kept() {
    let engine = engine_keeping_comments();
    let compiled = engine.compile(&docx_with_comment()).unwrap();
    let rendered = engine
        .render(&compiled, &serde_json::json!({"name": "An"}))
        .unwrap();
    let limits = bloomcast_core::ooxml::Limits::default();
    let out = bloomcast_core::ooxml::Package::read(&rendered.document, &limits).unwrap();
    assert!(out.part("word/comments.xml").is_some());
    let document = String::from_utf8(out.part("word/document.xml").unwrap().to_vec()).unwrap();
    assert!(document.contains("commentReference"));
}

#[test]
fn tracked_changes_are_a_warning_per_part() {
    let body = concat!(
        "<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p>",
        r#"<w:p><w:ins w:id="1" w:author="A"><w:r><w:t>new</w:t></w:r></w:ins>"#,
        r#"<w:del w:id="2" w:author="A"><w:r><w:delText>old</w:delText></w:r></w:del>"#,
        r#"<w:del w:id="3" w:author="A"><w:r><w:delText>older</w:delText></w:r></w:del></w:p>"#,
    );
    let header =
        r#"<w:p><w:pPr><w:pPrChange w:id="4" w:author="A"><w:pPr/></w:pPrChange></w:pPr></w:p>"#;
    let compiled = Engine::default().compile(&docx(body, header)).unwrap();
    let w105: Vec<String> = compiled
        .diagnostics
        .iter()
        .filter(|d| d.code == "W105")
        .map(ToString::to_string)
        .collect();
    assert_eq!(w105.len(), 2, "{w105:?}");
    assert!(
        w105[0].contains("(2 deletions, 1 insertion)") && w105[0].contains("paragraph 2"),
        "{}",
        w105[0]
    );
    assert!(w105[1].contains("1 formatting change"), "{}", w105[1]);
    assert!(w105[1].contains("header1.xml"), "{}", w105[1]);

    let clean = Engine::default()
        .compile(&docx("<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p>", ""))
        .unwrap();
    assert!(clean.diagnostics.iter().all(|d| d.code != "W105"));
}

#[test]
fn sub_templates_in_a_header_are_e012() {
    let header = "<w:p><w:r><w:t>{{> logo}}</w:t></w:r></w:p>";
    let engine = Engine::new(Options::default().with_partials(|_: &str| None::<Vec<u8>>));
    let Err(CoreError::Template(diagnostics)) = engine.compile(&docx("<w:p/>", header)) else {
        panic!("expected E012");
    };
    assert_eq!(diagnostics[0].code, "E012");
    assert!(diagnostics[0].message.contains("only in the document body"));
}
