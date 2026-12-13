//! JSON Schema inferred from a template's tags, and data checked against it
//! (`docs/04-template-syntax.md` §10).

use std::io::{Cursor, Write};

use bloomcast_core::{CompiledTemplate, Engine, Options};
use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A package whose body holds one paragraph per entry of `body` and whose
/// header holds `header`.
fn compile(body: &[&str], header: &str) -> CompiledTemplate {
    let body: String = body
        .iter()
        .map(|text| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
        .collect();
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
        (
            "word/header1.xml",
            format!("<w:hdr {NS}><w:p><w:r><w:t>{header}</w:t></w:r></w:p></w:hdr>"),
        ),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    let docx = writer.finish().unwrap().into_inner();
    Engine::default().compile(&docx).unwrap()
}

fn messages(engine: &Engine, compiled: &CompiledTemplate, data: Value) -> Vec<String> {
    engine
        .validate(compiled, &data)
        .iter()
        .map(|d| format!("{} {}", d.code, d.message))
        .collect()
}

#[test]
fn printed_and_formatted_values() {
    let compiled = compile(
        &[
            "{{customer.name}} {{total | money}} {{signed | date:\"DD/MM/YYYY\"}}",
            "{{note ?? \"None\"}} {{rate | default:\"-\"}} {{agreed | checkbox}}",
        ],
        "{{company}}",
    );
    let schema = compiled.schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["type"], "object");
    let properties = &schema["properties"];
    // An object whose field is required cannot be null.
    assert_eq!(properties["customer"]["type"], "object");
    assert_eq!(
        properties["customer"]["properties"]["name"]["type"],
        json!(["string", "number", "boolean", "null"])
    );
    assert_eq!(
        properties["total"]["type"],
        json!(["string", "number", "null"])
    );
    assert!(properties["total"]["pattern"].is_string());
    assert_eq!(properties["signed"]["type"], json!(["string", "null"]));
    // Fallbacks and checkboxes take anything and are optional.
    for name in ["note", "rate", "agreed"] {
        assert_eq!(properties[name], json!({}), "{name}");
    }
    // The header's tags count too.
    assert!(properties["company"].is_object());
    assert_eq!(
        schema["required"],
        json!(["company", "customer", "signed", "total"])
    );
}

#[test]
fn loops_conditions_and_scopes() {
    let compiled = compile(
        &[
            "{{#each items as |item i|}}{{item.name}} {{qty | number}} {{../currency}} {{@root.title}} {{i}} {{@index}}{{/each}}",
            "{{#if vip}}{{discount}}{{else if tier == \"gold\"}}{{bonus}}{{/if}}",
            "{{#each tags as |t|}}{{t}}{{/each}}",
            "{{first[0].label}}",
        ],
        "",
    );
    let schema = compiled.schema();
    let properties = &schema["properties"];
    let items = &properties["items"];
    assert_eq!(items["type"], json!(["array", "null"]));
    // Unaliased paths in a loop still read the item.
    assert_eq!(items["items"]["required"], json!(["name", "qty"]));
    assert_eq!(items["items"]["type"], "object");
    // A path out of a loop is not required: the loop may be empty.
    for name in ["currency", "title", "vip", "tier", "discount", "bonus"] {
        assert!(properties[name].is_object(), "{name}");
    }
    assert_eq!(
        properties["tags"]["items"]["type"],
        json!(["string", "number", "boolean", "null"])
    );
    // An item picked by position: the list is required, its fields are not.
    assert_eq!(properties["first"]["type"], "array");
    assert!(properties["first"]["items"].get("required").is_none());
    assert_eq!(schema["required"], json!(["first", "items", "tags"]));
}

#[test]
fn images_are_objects_with_data_or_ref() {
    let compiled = compile(&["{{%logo width=\"2cm\"}}"], "");
    let logo = &compiled.schema()["properties"]["logo"];
    assert_eq!(logo["type"], json!(["object", "null"]));
    assert!(logo["properties"]["data"].is_object());
    assert_eq!(
        logo["anyOf"],
        json!([{"required": ["data"]}, {"required": ["ref"]}])
    );
}

#[test]
fn validation_reports_problems_with_json_pointers() {
    let compiled = compile(
        &[
            "{{#each items}}{{name}} {{price | money}}{{/each}}",
            "{{#if show}}{{hidden.value}}{{/if}} {{when | date}} {{%logo}}",
        ],
        "",
    );
    let engine = Engine::default();
    let problems = messages(
        &engine,
        &compiled,
        json!({
            "items": [{"name": "A", "price": "12.5"}, {"price": "n/a"}, {"name": [1]}],
            "hidden": {"value": {}},
            "when": "2026-02-30",
            "logo": {"url": "x"}
        }),
    );
    assert_eq!(
        problems,
        [
            "W102 /hidden/value: expected text, a number, a boolean or null, found an object",
            "W101 /items/1/name: missing from the data",
            "W102 /items/1/price: expected a number, found \"n/a\"",
            "W102 /items/2/name: expected text, a number, a boolean or null, found a list",
            "W101 /items/2/price: missing from the data",
            "W102 /logo: an image needs \"data\" or \"ref\"",
            "W102 /when: \"2026-02-30\" is not a valid date",
        ]
    );
    // Good data passes; strict mode makes problems errors.
    let good = json!({"items": [], "when": "2026-02-28", "logo": null});
    assert!(messages(&engine, &compiled, good).is_empty());
    let strict = Engine::new(Options {
        strict: true,
        ..Options::default()
    });
    assert_eq!(
        messages(&strict, &compiled, json!({"items": null, "logo": null})),
        ["E011 /when: missing from the data"]
    );
}

#[test]
fn validation_agrees_with_rendering() {
    // Whatever validation accepts renders without data warnings.
    let compiled = compile(
        &["{{a.b}} {{n | number:2}} {{#each list}}{{x}}{{/each}} {{d | date}}"],
        "",
    );
    let engine = Engine::default();
    let data = json!({"a": {"b": 1}, "n": " 3.5 ", "list": [{"x": true}], "d": "2026-12-13T08:00"});
    assert!(engine.validate(&compiled, &data).is_empty());
    let rendered = engine.render(&compiled, &data).unwrap();
    assert!(
        rendered.diagnostics.is_empty(),
        "{:?}",
        rendered.diagnostics
    );
}

#[test]
fn fixtures_data_matches_their_schema() {
    // Each fixture's data renders without data warnings, so it must also
    // pass validation against the template's own schema.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut checked = 0;
    for entry in std::fs::read_dir(root).unwrap() {
        let dir = entry.unwrap().path();
        let partials = dir.join("partials");
        let engine = Engine::new(Options::default().with_partials(move |name: &str| {
            std::fs::read(partials.join(name).join("template.docx")).ok()
        }));
        let (Ok(template), Ok(data)) = (
            std::fs::read(dir.join("template.docx")),
            std::fs::read(dir.join("data.json")),
        ) else {
            continue;
        };
        let data: Value = serde_json::from_slice(&data).unwrap();
        let compiled = engine.compile(&template).unwrap();
        let rendered = engine.render(&compiled, &data).unwrap();
        let rendering: Vec<_> = rendered
            .diagnostics
            .iter()
            .filter(|d| d.code.starts_with("W10") && d.code != "W103" && d.code != "W104")
            .collect();
        let validation = engine.validate(&compiled, &data);
        assert_eq!(
            validation.is_empty(),
            rendering.is_empty(),
            "{}: validation {validation:?}, rendering {rendering:?}",
            dir.display()
        );
        checked += 1;
    }
    assert!(checked >= 5, "{checked} fixtures");
}
