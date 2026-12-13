//! Presentation templates (PPTX): tags in slide text, slides repeated or
//! removed with `scope="slide"`, and tags slides cannot hold.

use std::path::Path;

use bloomcast_core::ooxml::{Limits, Package};
use bloomcast_core::{CoreError, Engine};
use serde_json::{Value, json};

fn fixture() -> (Vec<u8>, Value) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/presentation-slides");
    let template = std::fs::read(root.join("template.pptx")).unwrap();
    let data = serde_json::from_slice(&std::fs::read(root.join("data.json")).unwrap()).unwrap();
    (template, data)
}

/// The fixture with one slide's XML replaced (and optional extra parts).
fn with_slide(slide: usize, xml: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let (template, _) = fixture();
    let mut package = Package::read(&template, &Limits::default()).unwrap();
    let original = String::from_utf8(
        package
            .part(&format!("ppt/slides/slide{slide}.xml"))
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let start = original.find("<p:sp>").unwrap();
    let end = original.rfind("</p:spTree>").unwrap();
    let edited = format!("{}{xml}{}", &original[..start], &original[end..]);
    package
        .set_part(&format!("ppt/slides/slide{slide}.xml"), edited.into_bytes())
        .unwrap();
    for (name, data) in extra {
        package.set_part(name, data.as_bytes().to_vec()).unwrap();
    }
    package.write().unwrap()
}

fn text_box(paragraphs: &[&str]) -> String {
    let body: String = paragraphs
        .iter()
        .map(|p| format!(r#"<a:p><a:r><a:rPr lang="vi-VN"/><a:t>{p}</a:t></a:r></a:p>"#))
        .collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Box"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

/// Slide texts in presentation order, one string per slide.
fn slide_texts(pptx: &[u8]) -> Vec<String> {
    let package = Package::read(pptx, &Limits::default()).unwrap();
    let presentation =
        String::from_utf8_lossy(package.part("ppt/presentation.xml").unwrap()).to_string();
    let rels = package.relationships_of("ppt/presentation.xml").unwrap();
    let mut texts = Vec::new();
    for chunk in presentation.split("r:id=\"").skip(1) {
        let id = &chunk[..chunk.find('"').unwrap()];
        let Some(rel) = rels
            .iter()
            .find(|r| r.id == id && r.rel_type.ends_with("/slide"))
        else {
            continue;
        };
        let xml = String::from_utf8_lossy(package.part(&rel.target).unwrap()).to_string();
        let text: Vec<&str> = xml
            .split("<a:t>")
            .skip(1)
            .map(|t| &t[..t.find("</a:t>").unwrap()])
            .collect();
        texts.push(text.join("|"));
    }
    texts
}

fn errors(template: &[u8]) -> Vec<String> {
    match Engine::default().compile(template) {
        Err(CoreError::Template(diagnostics)) => {
            diagnostics.iter().map(ToString::to_string).collect()
        }
        other => panic!("expected template errors, got {other:?}"),
    }
}

#[test]
fn slides_repeat_and_conditions_keep_or_remove_them() {
    let (template, data) = fixture();
    let engine = Engine::default();
    let compiled = engine.compile(&template).unwrap();
    assert!(compiled.is_presentation() && !compiled.is_spreadsheet());
    let rendered = engine.render(&compiled, &data).unwrap();
    assert!(
        rendered.diagnostics.is_empty(),
        "{:?}",
        rendered.diagnostics
    );
    let texts = slide_texts(&rendered.document);
    assert_eq!(texts.len(), 5, "{texts:#?}");
    assert!(texts[1].starts_with("1. Máy lọc nước"), "{}", texts[1]);
    assert!(texts[2].starts_with("2. Nồi chiên"), "{}", texts[2]);
    assert!(texts[3].starts_with("3. Quạt đứng"), "{}", texts[3]);
    assert!(texts[4].starts_with("Tổng kết"));
    assert!(!texts.iter().any(|t| t.contains("{{") || t.contains("nháp")));

    let package = Package::read(&rendered.document, &Limits::default()).unwrap();
    assert!(
        package.part("ppt/slides/slide4.xml").is_none(),
        "removed slide is deleted"
    );
    for name in package
        .part_names()
        .filter(|n| n.starts_with("ppt/slides/slide"))
    {
        let xml = String::from_utf8_lossy(package.part(name).unwrap());
        assert!(!xml.contains("xml:space"), "{name}: a:t takes no xml:space");
        assert!(
            !xml.contains("Loop marker"),
            "{name}: the marker box is removed"
        );
    }
}

#[test]
fn an_empty_loop_removes_the_slide_and_its_notes() {
    let (template, mut data) = fixture();
    data["products"] = json!([]);
    data["final"] = json!(false);
    let notes = r#"<?xml version="1.0" encoding="UTF-8"?><p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:t>Notes for {{title}}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#;
    let mut package = Package::read(&template, &Limits::default()).unwrap();
    package
        .set_part("ppt/notesSlides/notesSlide1.xml", notes.as_bytes().to_vec())
        .unwrap();
    package
        .add_relationship(
            "ppt/slides/slide2.xml",
            "rIdNotes",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
            "../notesSlides/notesSlide1.xml",
        )
        .unwrap();
    package
        .set_part("ppt/notesSlides/notesSlide2.xml", notes.as_bytes().to_vec())
        .unwrap();
    package
        .add_relationship(
            "ppt/slides/slide1.xml",
            "rIdNotes",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
            "../notesSlides/notesSlide2.xml",
        )
        .unwrap();
    let engine = Engine::default();
    let rendered = engine
        .render(&engine.compile(&package.write().unwrap()).unwrap(), &data)
        .unwrap();
    let texts = slide_texts(&rendered.document);
    assert_eq!(
        texts.len(),
        3,
        "title, summary and the draft slide: {texts:#?}"
    );
    assert!(texts[2].contains("Bản nháp"));
    let output = Package::read(&rendered.document, &Limits::default()).unwrap();
    assert!(output.part("ppt/slides/slide2.xml").is_none());
    assert!(output.part("ppt/notesSlides/notesSlide1.xml").is_none());
    let kept = String::from_utf8_lossy(output.part("ppt/notesSlides/notesSlide2.xml").unwrap());
    assert!(
        kept.contains("Notes for Danh mục sản phẩm"),
        "notes are rendered: {kept}"
    );
    let presentation = String::from_utf8_lossy(output.part("ppt/presentation.xml").unwrap());
    assert!(!presentation.contains("r:id=\"rId3\""));
}

#[test]
fn slide_blocks_are_checked() {
    let unclosed = with_slide(
        3,
        &text_box(&["{{#each xs scope=\"slide\"}}", "{{x}}"]),
        &[],
    );
    assert!(
        errors(&unclosed)[0].contains("not closed"),
        "{:?}",
        errors(&unclosed)
    );

    let with_else = with_slide(
        3,
        &text_box(&["{{#if a scope=\"slide\"}}", "{{else}}", "{{/if}}"]),
        &[],
    );
    assert!(errors(&with_else)[0].contains("not supported with scope=\"slide\""));

    let twice = with_slide(
        3,
        &text_box(&[
            "{{#if a scope=\"slide\"}}{{/if}}",
            "{{#if b scope=\"slide\"}}{{/if}}",
        ]),
        &[],
    );
    assert!(
        errors(&twice)[0].contains("only one block"),
        "{:?}",
        errors(&twice)
    );

    let word_only = with_slide(3, &text_box(&["{{%logo}} {{pagebreak}} {{~html}}"]), &[]);
    let messages = errors(&word_only);
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(
        messages.iter().all(|m| m.starts_with("E001")),
        "{messages:?}"
    );
    assert!(messages[0].contains("alt text"));
}

#[test]
fn slide_scope_outside_a_presentation_is_an_error() {
    let template = docx(
        r#"<w:p><w:r><w:t>{{#each xs scope="slide"}}{{x}}</w:t></w:r></w:p><w:p><w:r><w:t>{{/each}}</w:t></w:r></w:p>"#,
    );
    let messages = errors(&template);
    assert!(
        messages[0].contains("only allowed on a presentation slide"),
        "{messages:?}"
    );
}

#[test]
fn the_schema_covers_repeated_slides() {
    let (template, _) = fixture();
    let schema = Engine::default().compile(&template).unwrap().schema();
    let products = &schema["properties"]["products"];
    assert!(products["type"].to_string().contains("array"), "{schema:#}");
    let item = &products["items"]["properties"];
    for field in ["name", "price", "photo", "specs", "note", "discount"] {
        assert!(item.get(field).is_some(), "{field}: {schema:#}");
    }
    assert!(schema["properties"].get("show_summary").is_some());
}

#[test]
fn runs_differing_only_in_language_merge_but_formatting_is_kept() {
    // `{{` and `name}}` split over runs that differ in language only.
    let split = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Box"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="vi-VN" b="1" dirty="0"/><a:t>Hi {{</a:t></a:r><a:r><a:rPr lang="en-US" b="1"/><a:t>name}}!</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let engine = Engine::default();
    let compiled = engine.compile(&with_slide(3, split, &[])).unwrap();
    assert!(
        compiled.diagnostics.is_empty(),
        "{:?}",
        compiled.diagnostics
    );
    let rendered = engine.render(&compiled, &json!({"name": "An"})).unwrap();
    let package = Package::read(&rendered.document, &Limits::default()).unwrap();
    let xml = String::from_utf8_lossy(package.part("ppt/slides/slide3.xml").unwrap());
    assert!(xml.contains(r#"b="1""#) && xml.contains("Hi An"), "{xml}");
}

/// A minimal DOCX whose body is `body`.
fn docx(body: &str) -> Vec<u8> {
    let mut package = Package::read(&fixture_docx(), &Limits::default()).unwrap();
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    package
        .set_part("word/document.xml", document.into_bytes())
        .unwrap();
    package.write().unwrap()
}

fn fixture_docx() -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/invoice-basic");
    std::fs::read(root.join("template.docx")).unwrap()
}

/// Random edits of the repeated slide (elements moved, removed, duplicated,
/// tags inserted) never panic and never give broken XML.
#[test]
fn random_slides_never_break_the_output() {
    let (template, data) = fixture();
    let limits = Limits::default();
    let original = Package::read(&template, &limits).unwrap();
    let slide =
        String::from_utf8(original.part("ppt/slides/slide2.xml").unwrap().to_vec()).unwrap();
    let pieces: Vec<&str> = slide.split_inclusive('>').collect();
    let inserts = [
        r#"<a:p><a:r><a:t>{{#each products scope="slide"}}</a:t></a:r></a:p>"#,
        r#"<a:p><a:r><a:t>{{/each}}{{#if note}}</a:t></a:r></a:p>"#,
        "<a:t>{{/if}}</a:t>",
        r#"<a:tr h="1"><a:tc><a:txBody><a:p><a:r><a:t>{{#each p.specs}}{{name}}</a:t></a:r></a:p></a:txBody></a:tc></a:tr>"#,
        "<a:r><a:t>{{p.name}}{{/each}}</a:t></a:r>",
        r#"<p:cNvPr id="7" name="x" descr="{{%p.photo}}"/>"#,
        "<a:br/>",
    ];
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n as u64).unwrap()
    };
    let engine = Engine::default();
    for _ in 0..300 {
        let mut parts: Vec<String> = pieces.iter().map(ToString::to_string).collect();
        for _ in 0..1 + next(4) {
            let at = next(parts.len());
            match next(3) {
                0 => {
                    parts.remove(at);
                }
                1 => parts.insert(at, inserts[next(inserts.len())].to_string()),
                _ => {
                    let copy = parts[next(parts.len())].clone();
                    parts.insert(at, copy);
                }
            }
        }
        let mut package = Package::read(&template, &limits).unwrap();
        package
            .set_part("ppt/slides/slide2.xml", parts.concat().into_bytes())
            .unwrap();
        let Ok(edited) = package.write() else {
            continue;
        };
        let Ok(compiled) = engine.compile(&edited) else {
            continue;
        };
        let Ok(rendered) = engine.render(&compiled, &data) else {
            continue;
        };
        let output = Package::read(&rendered.document, &limits).unwrap();
        let names: Vec<String> = output
            .part_names()
            .filter(|n| n.ends_with(".xml") || n.ends_with(".rels"))
            .map(ToString::to_string)
            .collect();
        for name in names {
            let xml = output.part(&name).unwrap();
            let mut reader = quick_xml::Reader::from_reader(xml);
            loop {
                match reader.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {e}\n{}", String::from_utf8_lossy(xml)),
                }
            }
        }
    }
}
