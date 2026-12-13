//! Sub-templates `{{> name}}`: the body of another template inserted at
//! compile time, compiled in the data scope where the tag stands.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use bloomcast_core::{CoreError, Engine, Options};
use serde_json::json;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SECT: &str = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#;

fn docx_with(root_attrs: &str, body: &str) -> Vec<u8> {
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
            format!(
                r#"<w:document xmlns:w="{W}"{root_attrs}><w:body>{body}</w:body></w:document>"#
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

fn docx(body: &str) -> Vec<u8> {
    docx_with("", body)
}

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn engine(partials: &[(&str, Vec<u8>)]) -> Engine {
    let map: BTreeMap<String, Vec<u8>> = partials
        .iter()
        .map(|(name, bytes)| ((*name).to_string(), bytes.clone()))
        .collect();
    Engine::new(Options::default().with_partials(map))
}

fn document(docx: &[u8]) -> String {
    let mut archive = ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut text = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn errors(result: Result<bloomcast_core::CompiledTemplate, CoreError>) -> Vec<String> {
    match result {
        Err(CoreError::Template(diagnostics)) => diagnostics
            .iter()
            .map(|d| format!("{} {}", d.code, d.message))
            .collect(),
        other => panic!(
            "expected template errors, got {:?}",
            other.map(|c| c.partials)
        ),
    }
}

#[test]
fn inserts_the_body_and_renders_its_tags() {
    let terms = docx(&format!("{}{}{SECT}", p("Terms for {{name}}"), p("Signed")));
    let main = docx(&format!(
        "{}{}{}{SECT}",
        p("Title"),
        p("{{> terms}}"),
        p("End")
    ));
    let engine = engine(&[("terms", terms)]);
    let compiled = engine.compile(&main).unwrap();
    assert_eq!(compiled.partials, ["terms"]);
    let out = document(
        &engine
            .render(&compiled, &json!({"name": "Ann"}))
            .unwrap()
            .document,
    );
    let order = ["Title", "Terms for Ann", "Signed", "End"]
        .map(|t| out.find(t).unwrap_or_else(|| panic!("{t} missing: {out}")));
    assert!(order.is_sorted(), "{out}");
    assert!(!out.contains("{{"), "{out}");
    // The sub-template's page setup is dropped; the main one stays.
    assert_eq!(out.matches("<w:sectPr>").count(), 1, "{out}");
}

#[test]
fn a_sub_template_inside_a_loop_uses_the_loop_item() {
    let line = docx(&format!("{}{SECT}", p("- {{label}}")));
    let main = docx(&format!(
        "{}{}{}{SECT}",
        p("{{#each items}}"),
        p("{{> line}}"),
        p("{{/each}}")
    ));
    let engine = engine(&[("line", line)]);
    let compiled = engine.compile(&main).unwrap();
    let data = json!({"items": [{"label": "a"}, {"label": "b"}]});
    let out = document(&engine.render(&compiled, &data).unwrap().document);
    assert!(out.contains("- a") && out.contains("- b"), "{out}");
}

#[test]
fn nested_sub_templates_and_the_schema_see_their_tags() {
    let inner = docx(&format!("{}{SECT}", p("{{total | money}}")));
    let outer = docx(&format!("{}{}{SECT}", p("{{> inner}}"), p("{{> inner}}")));
    let main = docx(&format!("{}{SECT}", p("{{> outer}}")));
    let engine = engine(&[("inner", inner), ("outer", outer)]);
    let compiled = engine.compile(&main).unwrap();
    assert_eq!(compiled.partials, ["outer", "inner"]);
    let schema = compiled.schema().to_string();
    assert!(schema.contains("\"total\""), "{schema}");
}

#[test]
fn a_sub_template_including_itself_stops() {
    let me = docx(&format!("{}{SECT}", p("{{> me}}")));
    let main = docx(&format!("{}{SECT}", p("{{> me}}")));
    let found = errors(engine(&[("me", me)]).compile(&main));
    assert!(
        found[0].starts_with("E012") && found[0].contains("include itself"),
        "{found:?}"
    );
}

#[test]
fn problems_are_e012() {
    let plain = docx(&format!("{}{SECT}", p("x")));
    let cases = [
        (p("see {{> plain}}"), "alone in its own paragraph"),
        (p("{{> missing}}"), "no sub-template named \"missing\""),
        (
            r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>{{> plain}}</w:t></w:r></w:p>"#.to_string(),
            "ends a section",
        ),
    ];
    for (body, expected) in cases {
        let main = docx(&format!("{body}{SECT}"));
        let found = errors(engine(&[("plain", plain.clone())]).compile(&main));
        assert!(
            found
                .iter()
                .any(|e| e.starts_with("E012") && e.contains(expected)),
            "{body}: {found:?}"
        );
    }
    let main = docx(&format!("{}{SECT}", p("{{> plain}}")));
    let found = errors(Engine::new(Options::default()).compile(&main));
    assert!(
        found[0].contains("no sub-templates were given"),
        "{found:?}"
    );
}

#[test]
fn bad_names_are_syntax_errors() {
    for tag in ["{{>}}", "{{> ../x}}", "{{> -x}}"] {
        let main = docx(&format!("{}{SECT}", p(tag)));
        let found = errors(engine(&[]).compile(&main));
        assert!(found[0].starts_with("E001"), "{tag}: {found:?}");
    }
}

#[test]
fn refuses_what_a_sub_template_cannot_carry_yet() {
    let picture = docx_with(
        &format!(r#" xmlns:r="{REL}""#),
        &format!(r#"<w:p><w:r><w:t>x</w:t></w:r><w:hyperlink r:id="rId9"/></w:p>{SECT}"#),
    );
    let list = docx(&format!(
        r#"<w:p><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>{SECT}"#
    ));
    let main = docx(&format!("{}{SECT}", p("{{> sub}}")));
    for (sub, expected) in [
        (picture, "reference to its own files"),
        (list, "list of its own"),
    ] {
        let found = errors(engine(&[("sub", sub)]).compile(&main));
        assert!(found[0].contains(expected), "{found:?}");
    }
}

#[test]
fn namespaces_the_body_needs_are_declared() {
    let sub = docx_with(
        r#" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#,
        &format!(r#"<w:p w14:paraId="1A2B3C4D"><w:r><w:t>x</w:t></w:r></w:p>{SECT}"#),
    );
    let main = docx(&format!("{}{SECT}", p("{{> sub}}")));
    let engine = engine(&[("sub", sub)]);
    let compiled = engine.compile(&main).unwrap();
    let out = document(&engine.render(&compiled, &json!({})).unwrap().document);
    assert!(out.contains("xmlns:w14="), "{out}");
}
