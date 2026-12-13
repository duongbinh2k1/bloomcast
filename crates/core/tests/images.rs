//! Images (S7): `{{%name}}` in text, image swap through a sample image's alt
//! text, image data as base64 or a host-resolved reference, headers.

use std::io::{Cursor, Write};
use std::sync::Arc;

use bloomcast_core::ooxml::{Limits, Package};
use bloomcast_core::{Engine, Options};
use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const NS: &str = concat!(
    r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#
);
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// A 1×1 PNG.
const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
/// 1 cm in EMU.
const CM: u64 = 360_000;
/// 1 px at 96 dpi in EMU.
const PX: u64 = 9_525;

/// JPEG header bytes for a `width`×`height` image (enough to read its size).
fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    bytes.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    bytes.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&[
        0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xFF, 0xD9,
    ]);
    bytes
}

fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// A sample picture whose alt text is `descr`, using relationship `rIdSample`.
fn sample_picture(descr: &str) -> String {
    format!(
        concat!(
            r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1234567" cy="765432"/>"#,
            r#"<wp:docPr id="7" name="Picture 7" descr="{}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
            r#"<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="sample.png"/><pic:cNvPicPr/></pic:nvPicPr>"#,
            r#"<pic:blipFill><a:blip r:embed="rIdSample"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
            r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1234567" cy="765432"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>"#,
            r#"</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        ),
        descr.replace('"', "&quot;")
    )
}

fn docx(body: &str, header: &str) -> Vec<u8> {
    let entries: Vec<(&str, Vec<u8>)> = vec![
        (
            "[Content_Types].xml",
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/></Types>"#.to_vec(),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#).into_bytes(),
        ),
        ("word/document.xml", format!("<w:document {NS}><w:body>{body}</w:body></w:document>").into_bytes()),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdSample" Type="{REL}/image" Target="media/sample.png"/><Relationship Id="rIdH" Type="{REL}/header" Target="header1.xml"/></Relationships>"#).into_bytes(),
        ),
        ("word/header1.xml", format!("<w:hdr {NS}>{header}</w:hdr>").into_bytes()),
        ("word/media/sample.png", b"sample bytes".to_vec()),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

struct Output {
    package: Package,
    warnings: Vec<String>,
}

impl Output {
    fn text(&self, part: &str) -> String {
        String::from_utf8(
            self.package
                .part(part)
                .unwrap_or_else(|| panic!("no {part}"))
                .to_vec(),
        )
        .unwrap()
    }

    /// Target of relationship `id` of `part`.
    fn target(&self, part: &str, id: &str) -> String {
        let rels = self.package.relationships_of(part).unwrap();
        let rel = rels
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no {id} in {rels:?}"));
        assert!(rel.rel_type.ends_with("/image"), "{rel:?}");
        rel.target.clone()
    }
}

fn embeds(xml: &str) -> Vec<String> {
    xml.split("r:embed=\"")
        .skip(1)
        .map(|r| r.split('"').next().unwrap().to_string())
        .collect()
}

fn attr_values(xml: &str, attribute: &str) -> Vec<u64> {
    xml.split(&format!(" {attribute}=\""))
        .skip(1)
        .map(|r| r.split('"').next().unwrap().parse().unwrap())
        .collect()
}

fn run(engine: &Engine, body: &str, header: &str, data: Value) -> Result<Output, Vec<String>> {
    let compiled = engine
        .compile(&docx(body, header))
        .map_err(|e| vec![e.to_string()])?;
    let rendered = engine.render(&compiled, &data).map_err(|e| match e {
        bloomcast_core::CoreError::Template(d) => d.iter().map(ToString::to_string).collect(),
        other => vec![other.to_string()],
    })?;
    let package = Package::read(&rendered.document, &Limits::default()).unwrap();
    for name in package.part_names() {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let mut reader = quick_xml::NsReader::from_reader(package.part(name).unwrap());
            loop {
                match reader.read_resolved_event() {
                    Ok((_, quick_xml::events::Event::Eof)) => break,
                    Ok((quick_xml::name::ResolveResult::Unknown(prefix), _)) => {
                        panic!("{name}: undeclared prefix {prefix:?}")
                    }
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {e}"),
                }
            }
        }
    }
    Ok(Output {
        package,
        warnings: rendered
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

fn render(body: &str, data: Value) -> Output {
    let output = run(&Engine::default(), body, "<w:p/>", data).unwrap();
    assert!(output.warnings.is_empty(), "{:?}", output.warnings);
    output
}

// ---------- {{%image}} in text ----------

#[test]
fn image_tag_becomes_a_drawing_with_a_new_media_part() {
    let out = render(
        &p(r#"Logo: {{%logo width="2cm"}}"#),
        json!({"logo": {"data": PNG_1X1}}),
    );
    let document = out.text("word/document.xml");
    assert!(!document.contains("{{"), "{document}");
    assert!(document.contains("Logo: </w:t><w:drawing>"), "{document}");
    let ids = embeds(&document);
    assert_eq!(ids.len(), 1);
    let target = out.target("word/document.xml", &ids[0]);
    assert!(
        target.starts_with("word/media/") && target.ends_with(".png"),
        "{target}"
    );
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD
        .decode(PNG_1X1)
        .unwrap();
    assert_eq!(out.package.part(&target), Some(png.as_slice()));
    assert_eq!(
        attr_values(&document, "cx"),
        [2 * CM, 2 * CM],
        "square image: height follows width"
    );
    assert_eq!(attr_values(&document, "cy"), [2 * CM, 2 * CM]);
}

#[test]
fn natural_size_and_explicit_sizes() {
    let resolver = |reference: &str| -> Result<Vec<u8>, String> {
        match reference {
            "wide" => Ok(jpeg(300, 100)),
            other => Err(format!("no image {other}")),
        }
    };
    let engine = Engine::new(Options::default().with_image_resolver(resolver));
    let body = [
        p("{{%a}}"),
        p(r#"{{%a height="1in"}}"#),
        p(r#"{{%a width="30mm" height="2cm"}}"#),
        p(r#"{{%a width="72pt"}}"#),
    ]
    .concat();
    let out = run(&engine, &body, "<w:p/>", json!({"a": {"ref": "wide"}})).unwrap();
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let document = out.text("word/document.xml");
    assert_eq!(
        attr_values(&document, "cx"),
        [
            300 * PX,
            300 * PX,
            3 * 914_400,
            3 * 914_400,
            3 * CM,
            3 * CM,
            914_400,
            914_400
        ]
    );
    assert_eq!(
        attr_values(&document, "cy"),
        [
            100 * PX,
            100 * PX,
            914_400,
            914_400,
            2 * CM,
            2 * CM,
            304_800,
            304_800
        ]
    );
    let target = out.target("word/document.xml", &embeds(&document)[0]);
    assert!(target.ends_with(".jpeg"), "{target}");
    let types = out.text("[Content_Types].xml");
    assert!(
        types.contains(r#"Extension="jpeg" ContentType="image/jpeg""#),
        "{types}"
    );
}

#[test]
fn repeated_image_shares_one_media_part_and_gets_unique_ids() {
    let body = [
        p("{{#each people}}"),
        p("{{name}} {{%photo}}"),
        p("{{/each}}"),
    ]
    .concat();
    let photo = json!({"data": PNG_1X1});
    let data = json!({"people": [{"name": "A", "photo": photo}, {"name": "B", "photo": photo}, {"name": "C", "photo": photo}]});
    let out = render(&body, data);
    let document = out.text("word/document.xml");
    let ids = embeds(&document);
    assert_eq!(ids.len(), 3);
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    let media = out
        .package
        .part_names()
        .filter(|n| n.starts_with("word/media/"))
        .count();
    assert_eq!(media, 2, "sample + one new image");
    let mut doc_pr: Vec<String> = document
        .split("<wp:docPr id=\"")
        .skip(1)
        .map(|r| r.split('"').next().unwrap().to_string())
        .collect();
    doc_pr.sort();
    doc_pr.dedup();
    assert_eq!(doc_pr.len(), 3);
}

#[test]
fn image_in_a_header() {
    let out = run(
        &Engine::default(),
        &p("x"),
        &p("{{%logo}}"),
        json!({"logo": {"data": PNG_1X1}}),
    )
    .unwrap();
    let header = out.text("word/header1.xml");
    let ids = embeds(&header);
    assert_eq!(ids.len(), 1);
    assert!(
        out.target("word/header1.xml", &ids[0])
            .starts_with("word/media/")
    );
    assert!(out.text("word/_rels/header1.xml.rels").contains(&ids[0]));
}

// ---------- swapping a sample image through its alt text ----------

#[test]
fn alt_text_tag_swaps_the_sample_image_and_keeps_its_size() {
    let out = render(
        &sample_picture("{{%logo}}"),
        json!({"logo": {"data": PNG_1X1}}),
    );
    let document = out.text("word/document.xml");
    let ids = embeds(&document);
    assert_eq!(ids.len(), 1);
    assert_ne!(ids[0], "rIdSample");
    assert!(out.target("word/document.xml", &ids[0]).ends_with(".png"));
    assert_eq!(
        attr_values(&document, "cx"),
        [1_234_567, 1_234_567],
        "size kept"
    );
    assert!(
        document.contains(r#"descr="""#),
        "tag removed from alt text: {document}"
    );
    assert_eq!(
        out.package.part("word/media/sample.png"),
        Some(&b"sample bytes"[..])
    );
}

#[test]
fn alt_text_tag_with_a_size_resizes_the_sample() {
    let out = render(
        &sample_picture(r#"{{%logo width="2cm"}}"#),
        json!({"logo": {"data": PNG_1X1}}),
    );
    let document = out.text("word/document.xml");
    assert_eq!(attr_values(&document, "cx"), [2 * CM, 2 * CM]);
    assert_eq!(attr_values(&document, "cy"), [2 * CM, 2 * CM]);
}

#[test]
fn missing_image_keeps_the_sample_with_a_warning() {
    let out = run(
        &Engine::default(),
        &sample_picture("{{%logo}}"),
        "<w:p/>",
        json!({}),
    )
    .unwrap();
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].starts_with("W101 "), "{:?}", out.warnings);
    let document = out.text("word/document.xml");
    assert_eq!(embeds(&document), ["rIdSample"]);
    assert!(document.contains(r#"descr="""#));
}

#[test]
fn alt_text_without_a_tag_is_left_alone() {
    let out = render(&sample_picture("Company logo"), json!({}));
    assert!(
        out.text("word/document.xml")
            .contains(r#"descr="Company logo""#)
    );
}

// ---------- problems ----------

#[test]
fn bad_image_data_is_a_data_warning_or_strict_error() {
    let cases = [
        json!({"img": {"data": "not base64!"}}),
        json!({"img": {"data": "aGVsbG8="}}), // "hello": not an image
        json!({"img": "plain text"}),
        json!({"img": {"ref": "x"}}), // no resolver
    ];
    for data in cases {
        let out = run(&Engine::default(), &p("[{{%img}}]"), "<w:p/>", data.clone()).unwrap();
        assert_eq!(out.warnings.len(), 1, "{data}: {:?}", out.warnings);
        assert!(
            out.warnings[0].starts_with("W102 "),
            "{data}: {:?}",
            out.warnings
        );
        assert!(out.text("word/document.xml").contains("[]"), "{data}");
        let strict = Engine::new(Options {
            strict: true,
            ..Options::default()
        });
        let errors = run(&strict, &p("[{{%img}}]"), "<w:p/>", data.clone())
            .err()
            .unwrap();
        assert!(errors[0].starts_with("E011 "), "{data}: {errors:?}");
    }
    let out = run(&Engine::default(), &p("[{{%img}}]"), "<w:p/>", json!({})).unwrap();
    assert!(out.warnings[0].starts_with("W101 "), "{:?}", out.warnings);
}

#[test]
fn invalid_size_options_fail_compilation() {
    for tag in [
        r#"{{%a width="4 parsecs"}}"#,
        r#"{{%a height="-2cm"}}"#,
        r#"{{%a width="auto" height="auto"}}"#,
    ] {
        let errors = run(&Engine::default(), &p(tag), "<w:p/>", json!({}))
            .err()
            .unwrap();
        assert!(errors[0].contains("E001"), "{tag}: {errors:?}");
    }
    let errors = run(
        &Engine::default(),
        &sample_picture(r#"{{%a width="big"}}"#),
        "<w:p/>",
        json!({}),
    )
    .err()
    .unwrap();
    assert!(errors[0].contains("E001"), "{errors:?}");
}

#[test]
fn data_urls_are_accepted() {
    let out = render(
        &p("{{%a}}"),
        json!({"a": {"data": format!("data:image/png;base64,{PNG_1X1}")}}),
    );
    assert_eq!(embeds(&out.text("word/document.xml")).len(), 1);
}

#[test]
fn resolver_is_shared_across_clones() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let options = Options::default().with_image_resolver(move |_: &str| {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(jpeg(10, 10))
    });
    let engine = Engine::new(options.clone());
    run(&engine, &p("{{%a}}"), "<w:p/>", json!({"a": {"ref": "r"}})).unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn null_image_means_no_image_without_a_warning() {
    let out = render(
        &[p("[{{%a}}]"), sample_picture("{{%b}}")].concat(),
        json!({"a": null, "b": null}),
    );
    let document = out.text("word/document.xml");
    assert!(document.contains("[]"), "{document}");
    assert_eq!(embeds(&document), ["rIdSample"]);
}

// ---------- {{%qr …}} and {{%barcode …}} ----------

/// Width and height of a PNG, from its header.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.starts_with(b"\x89PNG"), "not a PNG");
    let read = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    (read(16), read(20))
}

#[test]
fn qr_and_barcode_tags_draw_pictures_from_the_value_text() {
    let out = render(
        &p(r#"{{%qr link width="3cm"}} {{%barcode order}} {{%qr order level="H"}}"#),
        json!({"link": "https://example.com/o/1", "order": 1_234_567}),
    );
    let xml = out.text("word/document.xml");
    let ids = embeds(&xml);
    assert_eq!(ids.len(), 3);
    let sizes: Vec<(u32, u32)> = ids
        .iter()
        .map(|id| {
            png_size(
                out.package
                    .part(&out.target("word/document.xml", id))
                    .unwrap(),
            )
        })
        .collect();
    // QR: square, (version 2 = 25 modules + 8 quiet) × 4 px.
    assert_eq!(sizes[0], (132, 132));
    // Barcode of "1234567": wider than tall, 60 px high.
    assert_eq!(sizes[1].1, 60);
    assert!(sizes[1].0 > 150);
    assert_eq!(sizes[2].0, sizes[2].1);
    // The width option applies: 3 cm, square.
    let extents = attr_values(&xml, "cx");
    assert_eq!(extents[0], 3 * CM);
    assert_eq!(attr_values(&xml, "cy")[0], 3 * CM);
}

#[test]
fn a_qr_tag_in_alt_text_swaps_the_sample_picture() {
    let out = render(&sample_picture("{{%qr code}}"), json!({"code": "ABC"}));
    let xml = out.text("word/document.xml");
    let id = &embeds(&xml)[0];
    assert_ne!(id, "rIdSample");
    // The sample's size is kept.
    assert_eq!(attr_values(&xml, "cx")[0], 1_234_567);
}

#[test]
fn unusable_code_values_are_data_warnings_and_empty_values_draw_nothing() {
    let engine = Engine::default();
    let body = p("[{{%barcode text}}]");
    let out = run(&engine, &body, "<w:p/>", json!({"text": "Tiếng Việt"})).unwrap();
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("W102") && w.contains("printable ASCII")),
        "{:?}",
        out.warnings
    );
    let out = run(&engine, &body, "<w:p/>", json!({"text": ""})).unwrap();
    assert!(out.warnings.is_empty());
    assert!(embeds(&out.text("word/document.xml")).is_empty());
    let out = run(&engine, &p("{{%qr text}}"), "<w:p/>", json!({"text": [1]})).unwrap();
    assert!(out.warnings.iter().any(|w| w.contains("W102")));
}

#[test]
fn qr_and_barcode_values_are_text_in_the_schema() {
    let engine = Engine::default();
    let compiled = engine
        .compile(&docx(&p("{{%qr code}}{{%logo}}"), "<w:p/>"))
        .unwrap();
    let schema = compiled.schema();
    let code = &schema["properties"]["code"];
    assert!(code.to_string().contains("string"), "{code}");
    assert!(!code.to_string().contains("data"), "{code}");
}
