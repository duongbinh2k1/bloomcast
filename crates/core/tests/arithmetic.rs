//! Limited arithmetic (`docs/04-template-syntax.md` §8): `+ - * / %` on
//! exact decimals and `sum`/`count`/`min`/`max`/`avg` over lists.

use bloomcast_core::Engine;
use bloomcast_core::Options;
use bloomcast_core::ir::build_part;
use bloomcast_core::normalize::{Delimiters, normalize_part};
use bloomcast_core::render::render_part;
use bloomcast_core::syntax::{BUILTIN_FORMATTERS, parse_part, parse_tag};
use serde_json::{Value, json};

const HEAD: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#;
const TAIL: &str = "</w:body></w:document>";

fn render_with(
    text: &str,
    data: &Value,
    strict: bool,
) -> Result<(String, Vec<String>), Vec<String>> {
    let xml = format!("{HEAD}<w:p><w:r><w:t>{text}</w:t></w:r></w:p>{TAIL}");
    let delimiters = Delimiters::default();
    let normalized = normalize_part("word/document.xml", xml.as_bytes(), &delimiters).unwrap();
    let parsed = parse_part(&normalized, &delimiters, BUILTIN_FORMATTERS);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let nodes = build_part(&normalized, &parsed).unwrap();
    let strings = |d: &[bloomcast_core::Diagnostic]| d.iter().map(ToString::to_string).collect();
    let options = Options {
        strict,
        ..Options::default()
    };
    let (bytes, warnings) =
        render_part("word/document.xml", &nodes, data, &options).map_err(|e| strings(&e))?;
    let text = String::from_utf8(bytes).unwrap();
    let inner = text
        .split("<w:t xml:space=\"preserve\">")
        .nth(1)
        .unwrap_or_default();
    let inner = inner.split("</w:t>").next().unwrap_or_default().to_string();
    Ok((inner, strings(&warnings)))
}

fn text(tags: &str, data: Value) -> String {
    let (text, warnings) = render_with(tags, &data, false).unwrap();
    assert!(warnings.is_empty(), "{tags}: {warnings:?}");
    text
}

fn canonical(source: &str) -> String {
    parse_tag(source)
        .unwrap_or_else(|e| panic!("{source}: {e}"))
        .to_string()
}

#[test]
fn operators_parse_with_the_usual_precedence() {
    assert_eq!(canonical("a + b * c"), "(a + (b * c))");
    assert_eq!(canonical("(a + b) * c"), "((a + b) * c)");
    assert_eq!(canonical("a - b - c"), "((a - b) - c)");
    assert_eq!(canonical("a / 2 % 3"), "((a / 2) % 3)");
    assert_eq!(canonical("qty -1"), "(qty - 1)");
    assert_eq!(canonical("a * -1"), "(a * -1)");
    assert_eq!(canonical("price ?? 0 * qty"), "(price ?? (0 * qty))");
    assert_eq!(canonical("a * b > 100 and c"), "(((a * b) > 100) and c)");
    assert_eq!(
        canonical("total - discount | money"),
        "(total - discount) | money"
    );
    assert_eq!(
        canonical(r#"sum items "amount""#),
        r#"(sum items "amount")"#
    );
    assert_eq!(
        canonical(r#"sum items "price.net" * 1.1"#),
        r#"((sum items "price.net") * 1.1)"#
    );
    assert_eq!(canonical("count items"), "(count items)");
    // A field named like an aggregate stays a field.
    assert_eq!(canonical("sum"), "sum");
    assert_eq!(canonical("count | number"), "count | number");
    // Canonical forms parse back to themselves.
    for source in [
        "a + b * c",
        r#"avg @root.rows "x" / 2"#,
        "(max ../list) - 1",
    ] {
        let once = canonical(source);
        assert_eq!(canonical(&once), once);
    }
}

#[test]
fn arithmetic_is_exact_and_formatters_apply_to_the_result() {
    let data =
        json!({"qty": 3, "price": 19.99, "a": "0.1", "b": 0.2, "rate": 0.08, "base": 51500000});
    assert_eq!(text("{{qty * price}}", data.clone()), "59.97");
    assert_eq!(text("{{a + b}}", data.clone()), "0.3");
    assert_eq!(text("{{base * rate | money}}", data.clone()), "4.120.000 ₫");
    assert_eq!(
        text("{{10 / 4}}|{{2 / 3 | number:2}}|{{7 % 3}}", data.clone()),
        "2.5|0,67|1"
    );
    assert_eq!(text("{{qty - 5}}", data.clone()), "-2");
    assert_eq!(text("{{(qty + 1) * 2}}", data), "8");
}

#[test]
fn aggregates_over_lists_and_item_fields() {
    let data = json!({"items": [
        {"amount": 1500.5, "price": {"net": 10}},
        {"amount": "2000", "price": {"net": 20}},
        {"amount": null, "price": {"net": 30}},
        {"price": {}}
    ], "plain": [3, 1, 2], "none": []});
    assert_eq!(text(r#"{{sum items "amount"}}"#, data.clone()), "3500.5");
    assert_eq!(
        text(r#"{{count items}}|{{count items "amount"}}"#, data.clone()),
        "4|2"
    );
    assert_eq!(text(r#"{{avg items "price.net"}}"#, data.clone()), "20");
    assert_eq!(
        text("{{min plain}}|{{max plain}}|{{sum plain}}", data.clone()),
        "1|3|6"
    );
    assert_eq!(
        text("{{sum none}}|{{avg none}}|{{max none}}", data.clone()),
        "0||"
    );
    // In a loop, over the item's own list; outside, from the root.
    let nested = json!({"orders": [{"lines": [1, 2]}, {"lines": [5]}]});
    assert_eq!(
        text("{{#each orders}}{{sum lines}};{{/each}}", nested),
        "3;5;"
    );
}

#[test]
fn conditions_can_compare_computed_values() {
    let data = json!({"qty": 3, "price": 40, "items": [1, 2, 3]});
    assert_eq!(
        text(
            "{{#if qty * price > 100}}big{{else}}small{{/if}}",
            data.clone()
        ),
        "big"
    );
    assert_eq!(text("{{#if count items == 3}}three{{/if}}", data), "three");
}

#[test]
fn bad_operands_are_data_problems_and_print_nothing() {
    let data = json!({"qty": 3, "name": "x", "zero": 0, "n": null, "big": 1e30});
    let warn = |tags: &str| render_with(tags, &data, false).unwrap();
    let (out, warnings) = warn("[{{qty * name}}]");
    assert_eq!(out, "[]");
    assert!(
        warnings[0].contains("W102") && warnings[0].contains("name is not a number"),
        "{warnings:?}"
    );
    let (out, warnings) = warn("[{{qty / zero}}]");
    assert_eq!(out, "[]");
    assert!(warnings[0].contains("division by zero"));
    let (_, warnings) = warn("[{{qty * missing}}]");
    assert!(
        warnings[0].contains("W101") && warnings[0].contains("missing"),
        "{warnings:?}"
    );
    let (out, warnings) = warn("[{{qty * n}}][{{(qty * n) ?? 0}}]");
    assert_eq!(out, "[][0]");
    assert!(warnings.is_empty());
    let (_, warnings) = warn("[{{big * big}}]");
    assert!(warnings[0].contains("too large"));
    // A missing field in a test is not reported, as for any condition.
    let (_, warnings) = warn("{{#if missing * 2 > 1}}x{{/if}}");
    assert!(warnings.is_empty(), "{warnings:?}");
    let errors = render_with("[{{qty * name}}]", &data, true).unwrap_err();
    assert!(errors[0].contains("E011"));
}

#[test]
fn the_schema_asks_for_numbers_in_computations() {
    let body = format!(
        "{HEAD}<w:p><w:r><w:t>{{{{qty * price}}}} {{{{sum items \"amount\"}}}}</w:t></w:r></w:p><w:sectPr/>{TAIL}"
    );
    let package = minimal_docx(&body);
    let engine = Engine::default();
    let compiled = engine.compile(&package).unwrap();
    let schema = compiled.schema();
    let props = &schema["properties"];
    assert!(props["qty"].to_string().contains("number"), "{schema}");
    assert!(schema["required"].to_string().contains("price"), "{schema}");
    let amount = &props["items"]["items"]["properties"]["amount"];
    assert!(amount.to_string().contains("number"), "{schema}");
    let problems = engine.validate(
        &compiled,
        &json!({"qty": "x", "price": 1, "items": [{"amount": "n/a"}]}),
    );
    let text: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert!(text.iter().any(|t| t.contains("/qty")), "{text:?}");
    assert!(
        text.iter().any(|t| t.contains("/items/0/amount")),
        "{text:?}"
    );
}

fn minimal_docx(document: &str) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let entries = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_string()),
        ("_rels/.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/document.xml", document.to_string()),
    ];
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
