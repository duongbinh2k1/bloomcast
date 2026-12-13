//! Rich text (`{{~path}}`, `docs/en/guide/templates.md` §7): HTML values as
//! formatted runs inside a paragraph, or as paragraphs, lists and tables in
//! place of a paragraph holding only the tag.

use std::io::{Cursor, Write};

use bloomcast_core::ooxml::{Limits, Package, TargetMode};
use bloomcast_core::{Engine, Options};
use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn docx(body: &str) -> Vec<u8> {
    let entries: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#.into(),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        (
            "word/document.xml",
            format!(r#"<w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#),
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

struct Output {
    package: Package,
    body: String,
    warnings: Vec<String>,
}

fn render_with(options: Options, body: &str, data: Value) -> Result<Output, Vec<String>> {
    let engine = Engine::new(options);
    let compiled = engine
        .compile(&docx(body))
        .map_err(|e| vec![e.to_string()])?;
    let rendered = engine.render(&compiled, &data).map_err(|e| match e {
        bloomcast_core::CoreError::Template(d) => d.iter().map(ToString::to_string).collect(),
        other => vec![other.to_string()],
    })?;
    let package = Package::read(&rendered.document, &Limits::default()).unwrap();
    let document = String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap();
    // Well-formed, with every prefix declared.
    let mut reader = quick_xml::NsReader::from_reader(document.as_bytes());
    loop {
        match reader.read_resolved_event() {
            Ok((_, quick_xml::events::Event::Eof)) => break,
            Ok((quick_xml::name::ResolveResult::Unknown(prefix), _)) => {
                panic!("undeclared prefix {prefix:?} in {document}")
            }
            Ok(_) => {}
            Err(e) => panic!("{e}: {document}"),
        }
    }
    let body = document
        .split("<w:body>")
        .nth(1)
        .and_then(|b| b.split("</w:body>").next())
        .unwrap_or_default()
        .to_string();
    Ok(Output {
        package,
        body,
        warnings: rendered
            .diagnostics
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

fn render(body: &str, data: Value) -> Output {
    render_with(Options::default(), body, data).unwrap()
}

const RPR: &str = r#"<w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr>"#;

#[test]
fn inside_a_paragraph_the_html_becomes_runs_with_the_tag_run_formatting() {
    let body = format!(r#"<w:p><w:r>{RPR}<w:t>Note: {{{{~note}}}} end</w:t></w:r></w:p>"#);
    let out = render(&body, json!({"note": "plain <b>bold</b><br>next"}));
    assert_eq!(
        out.body,
        concat!(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">Note: </w:t></w:r>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">plain </w:t></w:r>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:b/><w:bCs/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">bold</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:br/></w:r>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">next</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve"> end</w:t></w:r></w:p>"#
        )
    );
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

#[test]
fn alone_in_its_paragraph_the_html_becomes_paragraphs_lists_and_tables() {
    let body = format!(
        r#"<w:p w14:paraId="1" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:pPr><w:spacing w:after="120"/></w:pPr><w:r>{RPR}<w:t>{{{{~content}}}}</w:t></w:r></w:p><w:p><w:r><w:t>after</w:t></w:r></w:p><w:sectPr/>"#
    );
    let html = "<h2>Terms</h2><p>First <i>point</i>.</p><ol><li>one</li><li>two</li></ol>\
                <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>";
    let out = render(&body, json!({ "content": html }));
    let body = &out.body;
    // Heading, paragraph, two items, the table, and the paragraph after it.
    assert_eq!(body.matches("<w:tbl>").count(), 1);
    let before_table = body.split("<w:tbl>").next().unwrap();
    assert_eq!(before_table.matches("<w:p>").count(), 4, "{body}");
    assert!(
        before_table
            .matches(r#"<w:spacing w:after="120"/>"#)
            .count()
            == 4
    );
    assert!(
        body.contains(r#"<w:sz w:val="28"/>"#),
        "h2 is 14 pt: {body}"
    );
    assert!(body.contains(">1.</w:t></w:r><w:r>"), "{body}");
    assert!(body.contains(r#"<w:ind w:left="720" w:hanging="360"/>"#));
    // The template paragraph and its tag are gone; the next one stays.
    assert!(
        !body.contains("w14:paraId") && !body.contains("{{"),
        "{body}"
    );
    assert!(body.ends_with("<w:p><w:r><w:t>after</w:t></w:r></w:p><w:sectPr/>"));
}

#[test]
fn a_tag_alone_in_a_table_cell_keeps_the_cell_ending_with_a_paragraph() {
    let body = r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>{{~cell}}</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr/>"#;
    let out = render(body, json!({"cell": "<table><tr><td>x</td></tr></table>"}));
    assert!(
        out.body.contains("</w:tbl><w:p></w:p></w:tc>"),
        "{}",
        out.body
    );
    let empty = render(body, json!({"cell": ""}));
    assert!(
        empty.body.contains("<w:tc><w:p></w:p></w:tc>"),
        "{}",
        empty.body
    );
}

#[test]
fn a_paragraph_with_other_content_keeps_the_tag_inline() {
    // Other text, another tag, a bookmark: the paragraph is not replaced.
    for paragraph in [
        r#"<w:p><w:r><w:t>{{~x}}</w:t></w:r><w:r><w:t>!</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>{{~x}}{{y}}</w:t></w:r></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="0" w:name="b"/><w:r><w:t>{{~x}}</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
    ] {
        let out = render(
            &format!("{paragraph}<w:sectPr/>"),
            json!({"x": "<p>a</p><p>b</p>", "y": "Y"}),
        );
        assert_eq!(
            out.body.matches("<w:p>").count() + out.body.matches("<w:p ").count(),
            1
        );
        assert!(out.body.contains("<w:br/>"), "{}", out.body);
    }
}

#[test]
fn the_paragraph_ending_a_section_is_never_replaced() {
    let body = r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>{{~x}}</w:t></w:r></w:p>"#;
    let out = render(body, json!({"x": "<p>a</p><p>b</p>"}));
    assert_eq!(out.body.matches("<w:sectPr/>").count(), 1);
    assert!(out.body.contains("<w:br/>"));
}

#[test]
fn links_get_external_relationships_reused_per_url() {
    let body = r#"<w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p><w:sectPr/>"#;
    let html = r#"<a href="https://example.com/a?x=1&amp;y=2">one</a> and
                  <a href="https://example.com/a?x=1&amp;y=2">again</a>
                  <a href="javascript:alert(1)">not a link</a>"#;
    let out = render(body, json!({ "x": html }));
    assert_eq!(out.body.matches("<w:hyperlink ").count(), 2, "{}", out.body);
    assert!(out.body.contains("not a link") && !out.body.contains("javascript"));
    let rels = out.package.relationships_of("word/document.xml").unwrap();
    let links: Vec<_> = rels
        .iter()
        .filter(|r| r.rel_type.ends_with("/hyperlink"))
        .collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].mode, TargetMode::External);
    assert_eq!(links[0].target, "https://example.com/a?x=1&y=2");
    assert!(out.body.contains(&format!(r#"r:id="{}""#, links[0].id)));
}

#[test]
fn inside_a_loop_each_item_renders_its_own_html() {
    let body = r#"<w:p><w:r><w:t>{{#each items as |html|}}</w:t></w:r></w:p><w:p><w:r><w:t>{{~html}}</w:t></w:r></w:p><w:p><w:r><w:t>{{/each}}</w:t></w:r></w:p><w:sectPr/>"#;
    let out = render(body, json!({"items": ["<b>a</b>", "<p>b</p><p>c</p>"]}));
    assert_eq!(out.body.matches("<w:p>").count(), 3, "{}", out.body);
    assert!(out.body.contains("<w:b/>"));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

#[test]
fn values_that_are_not_html_text() {
    let body = r#"<w:p><w:r><w:t>[{{~x}}]</w:t></w:r></w:p><w:sectPr/>"#;
    let number = render(body, json!({"x": 1.5}));
    assert!(number.body.contains(">1.5<"), "{}", number.body);
    let null = render(body, json!({"x": null}));
    assert!(null.body.contains(">[]<") && null.warnings.is_empty());
    let missing = render(body, json!({}));
    assert!(
        missing.warnings.iter().any(|w| w.contains("W101")),
        "{:?}",
        missing.warnings
    );
    let object = render(body, json!({"x": {"a": 1}}));
    assert!(object.warnings.iter().any(|w| w.contains("W102")));
    let strict = render_with(
        Options {
            strict: true,
            ..Options::default()
        },
        body,
        json!({"x": [1]}),
    );
    let Err(errors) = strict else {
        panic!("strict mode should fail")
    };
    assert!(errors.iter().any(|e| e.contains("E011")));
}

#[test]
fn text_is_escaped_and_normalized() {
    let body = r#"<w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p><w:sectPr/>"#;
    let out = render(
        body,
        json!({"x": "a &lt;b&gt; &amp; Tie\u{0302}\u{0301}ng"}),
    );
    assert!(out.body.contains("a &lt;b&gt; &amp; Tiếng"), "{}", out.body);
}

#[test]
fn html_tables_take_the_width_of_their_cell_or_of_the_page_text() {
    let table = json!({"x": "<table><tr><td>a</td><td>b</td></tr></table>"});
    let in_cell = r#"<w:tbl><w:tr><w:tc><w:tcPr><w:tcW w:w="4216" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr/>"#;
    let out = render(in_cell, table.clone());
    assert!(
        out.body.contains(r#"<w:tblW w:w="4000" w:type="dxa"/>"#),
        "{}",
        out.body
    );
    assert_eq!(out.body.matches(r#"<w:gridCol w:w="2000"/>"#).count(), 2);

    let on_page = r#"<w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1638"/></w:sectPr>"#;
    let out = render(on_page, table);
    assert!(
        out.body.contains(r#"<w:tblW w:w="9134" w:type="dxa"/>"#),
        "{}",
        out.body
    );
}

#[test]
fn random_html_never_breaks_the_document() {
    const PIECES: &[&str] = &[
        "<p>",
        "</p>",
        "<b>",
        "</b>",
        "<i>",
        "</i>",
        "<u>",
        "</s>",
        "<br>",
        "<br/>",
        "<ul>",
        "</ul>",
        "<ol>",
        "<li>",
        "</li>",
        "<h1>",
        "</h3>",
        "<table>",
        "</table>",
        "<tr>",
        "<td>",
        "</td>",
        "<th>",
        "<a href=\"https://e.x/?a&amp;b\">",
        "<a href='mailto:x'>",
        "</a>",
        "<a href=javascript:x>",
        "<script>",
        "</script>",
        "<!--",
        "-->",
        "<",
        ">",
        "&",
        "&amp;",
        "&#0;",
        "&#x110000;",
        "&#12;",
        "\u{1}",
        "\u{FFFE}",
        "\n",
        "\t",
        " ",
        "text",
        "Tiếng Việt",
        "e\u{301}",
        "]]>",
        "\"",
        "'",
        "<div",
        "</",
        "<!doctype x>",
    ];
    let template = docx(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">a {{~x}} b</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>{{~x}}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:hyperlink><w:r><w:t>{{~x}}</w:t></w:r></w:hyperlink></w:p><w:sectPr/>"#
    ));
    let engine = Engine::default();
    let compiled = engine.compile(&template).unwrap();
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..1500 {
        let mut html = String::new();
        for _ in 0..(state % 24) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            html.push_str(PIECES[(state % PIECES.len() as u64) as usize]);
        }
        state = state.wrapping_add(0x2545_F491_4F6C_DD1D);
        let rendered = engine.render(&compiled, &json!({ "x": html }));
        if let Err(err) = rendered {
            panic!("{html:?}: {err}");
        }
    }
}
