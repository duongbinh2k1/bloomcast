//! `{{#each … merge="field"}}`: vertical cell merges in a loop over table rows.

use std::io::{Cursor, Read, Write};

use bloomcast_core::{CoreError, Engine};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn docx(body: &str) -> Vec<u8> {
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
            format!(r#"<w:document xmlns:w="{W}"><w:body>{body}<w:sectPr/></w:body></w:document>"#),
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

fn cell(content: &str) -> String {
    format!("<w:tc><w:p><w:r><w:t>{content}</w:t></w:r></w:p></w:tc>")
}

fn table(rows: &[String]) -> String {
    format!("<w:tbl><w:tblGrid/>{}</w:tbl>", rows.concat())
}

fn row(cells: &[String]) -> String {
    format!("<w:tr>{}</w:tr>", cells.concat())
}

fn render(body: &str, data: &Value) -> String {
    let engine = Engine::default();
    let compiled = engine.compile(&docx(body)).unwrap();
    let rendered = engine.render(&compiled, data).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(rendered.document)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

/// Per rendered row, the cell at `index`: its vMerge (`R`estart, `C`ontinue,
/// `-` none) and its text.
fn column(xml: &str, index: usize) -> Vec<(char, String)> {
    xml.split("<w:tr>")
        .skip(1)
        .map(|row| {
            let cell = row.split("<w:tc>").nth(index + 1).unwrap_or_default();
            let cell = cell.split("</w:tc>").next().unwrap_or_default();
            let mark = if cell.contains(r#"<w:vMerge w:val="restart"/>"#) {
                'R'
            } else if cell.contains("<w:vMerge/>") {
                'C'
            } else {
                '-'
            };
            let text: String = cell
                .replace("<w:t>", r#"<w:t xml:space="preserve">"#)
                .split(r#"<w:t xml:space="preserve">"#)
                .skip(1)
                .map(|t| t.split("</w:t>").next().unwrap_or_default().to_string())
                .collect();
            (mark, text)
        })
        .collect()
}

fn groups() -> Value {
    json!({"items": [
        {"group": "A", "name": "a1"},
        {"group": "A", "name": "a2"},
        {"group": "B", "name": "b1"},
        {"group": null, "name": "x"},
        {"group": null, "name": "y"},
        {"group": "B", "name": "b2"},
        {"group": "B", "name": "b3"},
        {"group": "B", "name": "b4"}
    ]})
}

#[test]
fn consecutive_equal_keys_merge_the_cells_showing_the_field() {
    let body = table(&[row(&[
        cell(r#"{{#each items merge="group"}}{{group}}"#),
        cell("{{name}}{{/each}}"),
    ])]);
    let xml = render(&body, &groups());
    let first: Vec<char> = column(&xml, 0).iter().map(|(m, _)| *m).collect();
    assert_eq!(first, ['R', 'C', '-', '-', '-', 'R', 'C', 'C'], "{xml}");
    let texts: Vec<String> = column(&xml, 0).into_iter().map(|(_, t)| t).collect();
    assert_eq!(texts, ["A", "", "B", "", "", "B", "", ""], "{xml}");
    // The other column keeps every row's own content, unmerged.
    let names: Vec<(char, String)> = column(&xml, 1);
    assert!(names.iter().all(|(m, _)| *m == '-'), "{xml}");
    assert_eq!(names[7].1, "b4");
}

#[test]
fn works_with_marker_rows_an_alias_and_cell_properties() {
    let props = r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/><w:shd w:val="clear" w:fill="EEEEEE"/></w:tcPr><w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>{{it.group}}</w:t></w:r></w:p></w:tc>"#;
    let body = table(&[
        row(&[cell("Group"), cell("Name")]),
        row(&[cell(r#"{{#each items as |it| merge="group"}}"#), cell("")]),
        row(&[props.to_string(), cell("{{it.name}}")]),
        row(&[cell("{{/each}}"), cell("")]),
    ]);
    let xml = render(&body, &groups());
    let marks: Vec<char> = column(&xml, 0).iter().map(|(m, _)| *m).collect();
    assert_eq!(
        marks,
        ['-', 'R', 'C', '-', '-', '-', 'R', 'C', 'C'],
        "{xml}"
    );
    // vMerge goes after tcW and before shd; a continued cell keeps the
    // paragraph properties.
    assert!(
        xml.contains(r#"<w:tcW w:w="2000" w:type="dxa"/><w:vMerge w:val="restart"/><w:shd"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:vMerge/><w:shd w:val="clear" w:fill="EEEEEE"/></w:tcPr><w:p><w:pPr><w:jc w:val="center"/></w:pPr></w:p></w:tc>"#),
        "{xml}"
    );
}

#[test]
fn every_cell_showing_the_field_merges() {
    let body = table(&[row(&[
        cell(r#"{{#each items merge="group"}}{{group}}"#),
        cell("{{name}}"),
        cell("Total for {{group}}{{/each}}"),
    ])]);
    let xml = render(&body, &groups());
    let last: Vec<char> = column(&xml, 2).iter().map(|(m, _)| *m).collect();
    assert_eq!(last, ['R', 'C', '-', '-', '-', 'R', 'C', 'C'], "{xml}");
}

fn compile_error(body: &str) -> String {
    match Engine::default().compile(&docx(body)) {
        Err(CoreError::Template(d)) => format!("{} {}", d[0].code, d[0].message),
        other => panic!("expected an error, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn misuse_is_e005() {
    let paragraphs = r#"<w:p><w:r><w:t>{{#each items merge="group"}}</w:t></w:r></w:p><w:p><w:r><w:t>{{group}}</w:t></w:r></w:p><w:p><w:r><w:t>{{/each}}</w:t></w:r></w:p>"#;
    let cases = [
        (paragraphs.to_string(), "repeats one table row"),
        (
            table(&[row(&[
                cell(r#"{{#each items merge="group"}}{{name}}"#),
                cell("{{/each}}"),
            ])]),
            "no cell of the repeated row shows {{group}}",
        ),
        (
            table(&[
                row(&[cell(r#"{{#each items merge="group"}}{{group}}"#)]),
                row(&[cell("{{name}}{{/each}}")]),
            ]),
            "repeats one table row",
        ),
        (
            table(&[row(&[cell(
                r#"{{#each items merge="group | upper"}}{{group}}{{/each}}"#,
            )])]),
            "must name a field",
        ),
    ];
    for (body, expected) in cases {
        let error = compile_error(&body);
        assert!(
            error.starts_with("E005") && error.contains(expected),
            "{error}"
        );
    }
}
