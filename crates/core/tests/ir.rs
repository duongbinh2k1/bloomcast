//! Scope detection and IR building (S4). Each test shows the IR dump: `S "…"` is
//! static XML, `= x` an output, blocks print their resolved scope in brackets.

use bloomcast_core::ir::{build_part, dump};
use bloomcast_core::normalize::{Delimiters, normalize_part};
use bloomcast_core::syntax::{BUILTIN_FORMATTERS, parse_part};

const HEAD: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#;
const TAIL: &str = "</w:body></w:document>";

fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn tc(paragraphs: &[&str]) -> String {
    format!(
        "<w:tc>{}</w:tc>",
        paragraphs.iter().map(|t| p(t)).collect::<String>()
    )
}

fn tr(cells: &[&str]) -> String {
    format!(
        "<w:tr>{}</w:tr>",
        cells.iter().map(|c| tc(&[c])).collect::<String>()
    )
}

fn tbl(rows: &[String]) -> String {
    format!("<w:tbl>{}</w:tbl>", rows.concat())
}

fn sdt(content: &str) -> String {
    format!(
        r#"<w:sdt><w:sdtPr><w:lock w:val="sdtContentLocked"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>"#
    )
}

fn build(body: &str) -> Result<String, Vec<String>> {
    let xml = format!("{HEAD}{body}{TAIL}");
    let delimiters = Delimiters::default();
    let normalized = normalize_part("word/document.xml", xml.as_bytes(), &delimiters).unwrap();
    let parsed = parse_part(&normalized, &delimiters, BUILTIN_FORMATTERS);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    build_part(&normalized, &parsed)
        .map(|nodes| {
            dump(&nodes)
                .replace(&escaped(HEAD), "<doc>")
                .replace(TAIL, "</doc>")
        })
        .map_err(|diags| {
            diags
                .iter()
                .map(|d| format!("{} {}", d.code, d.message))
                .collect()
        })
}

/// How the dump (Debug strings) shows `text`.
fn escaped(text: &str) -> String {
    let debug = format!("{text:?}");
    debug[1..debug.len() - 1].to_string()
}

fn ir(body: &str) -> String {
    build(body).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn errors(body: &str) -> Vec<String> {
    match build(body) {
        Ok(dump) => panic!("expected errors, got:\n{dump}"),
        Err(errors) => errors,
    }
}

fn expect(body: &str, expected: &str) {
    let actual = ir(body);
    assert_eq!(
        actual.trim_end(),
        expected.trim(),
        "\n--- actual ---\n{actual}"
    );
}

// ---------- outputs ----------

#[test]
fn output_tags_and_preserved_whitespace() {
    expect(
        &p("Hi {{name}}!"),
        r#"
S "<doc><w:p><w:r><w:t xml:space=\"preserve\">Hi "
= name
S "!</w:t></w:r></w:p></doc>"
"#,
    );
}

#[test]
fn existing_space_preserve_is_not_duplicated() {
    expect(
        r#"<w:p><w:r><w:t xml:space="preserve">{{a | upper}}</w:t></w:r></w:p>"#,
        r#"
S "<doc><w:p><w:r><w:t xml:space=\"preserve\">"
= a | upper
S "</w:t></w:r></w:p></doc>"
"#,
    );
}

#[test]
fn image_and_rich_text_nodes() {
    expect(
        &p(r#"{{%logo width="4cm"}}{{~content}}"#),
        r#"
S "<doc><w:p><w:r><w:t xml:space=\"preserve\">"
%logo width="4cm"
~content
S "</w:t></w:r></w:p></doc>"
"#,
    );
}

// ---------- scope table, docs/en/guide/templates.md §3 ----------

#[test]
fn same_paragraph_is_inline() {
    expect(
        &p("A {{#each items}}[{{name}}]{{/each}} B"),
        r#"
S "<doc><w:p><w:r><w:t xml:space=\"preserve\">A "
#each items [inline]
  S "["
  = name
  S "]"
/each
S " B</w:t></w:r></w:p></doc>"
"#,
    );
}

#[test]
fn different_paragraphs_repeat_paragraphs_and_drop_marker_paragraphs() {
    expect(
        &[p("{{#each items}}"), p("Item {{name}}"), p("{{/each}}")].concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">Item "
  = name
  S "</w:t></w:r></w:p>"
/each
S "</doc>"
"#,
    );
}

#[test]
fn opening_paragraph_with_other_text_is_repeated_without_the_tag() {
    expect(
        &[p("List: {{#each items}}"), p("{{name}}"), p("{{/each}}")].concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">List: </w:t></w:r></w:p><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p>"
/each
S "</doc>"
"#,
    );
}

#[test]
fn first_and_last_cell_of_a_row_repeat_the_row() {
    expect(
        &tbl(&[tr(&["{{#each items}}{{name}}", "{{price}}{{/each}}"])]),
        r#"
S "<doc><w:tbl>"
#each items [row]
  S "<w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = price
  S "</w:t></w:r></w:p></w:tc></w:tr>"
/each
S "</w:tbl></doc>"
"#,
    );
}

#[test]
fn same_cell_different_paragraphs_repeat_the_row() {
    expect(
        &tbl(&[format!(
            "<w:tr>{}</w:tr>",
            tc(&["{{#each items}}", "{{name}}", "{{/each}}"])
        )]),
        r#"
S "<doc><w:tbl>"
#each items [row]
  S "<w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:tc></w:tr>"
/each
S "</w:tbl></doc>"
"#,
    );
}

#[test]
fn marker_rows_are_dropped_and_rows_between_repeat() {
    expect(
        &tbl(&[
            tr(&["Header"]),
            tr(&["{{#each items}}"]),
            tr(&["{{name}}"]),
            tr(&["{{/each}}"]),
        ]),
        r#"
S "<doc><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Header</w:t></w:r></w:p></w:tc></w:tr>"
#each items [row]
  S "<w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:tc></w:tr>"
/each
S "</w:tbl></doc>"
"#,
    );
}

#[test]
fn tags_on_two_rows_repeat_both_rows() {
    expect(
        &tbl(&[tr(&["{{#each items}}{{a}}"]), tr(&["{{b}}{{/each}}"])]),
        r#"
S "<doc><w:tbl>"
#each items [row]
  S "<w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = a
  S "</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = b
  S "</w:t></w:r></w:p></w:tc></w:tr>"
/each
S "</w:tbl></doc>"
"#,
    );
}

#[test]
fn tags_around_a_table_repeat_the_table() {
    expect(
        &[
            p("{{#each items}}"),
            tbl(&[tr(&["{{name}}"])]),
            p("{{/each}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"
/each
S "</doc>"
"#,
    );
}

#[test]
fn explicit_paragraph_scope_inside_a_cell() {
    expect(
        &tbl(&[format!(
            "<w:tr>{}</w:tr>",
            tc(&[
                r#"{{#each items scope="paragraph"}}"#,
                "{{name}}",
                "{{/each}}"
            ])
        )]),
        r#"
S "<doc><w:tbl><w:tr><w:tc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p>"
/each
S "</w:tc></w:tr></w:tbl></doc>"
"#,
    );
}

#[test]
fn explicit_table_scope_repeats_the_whole_table() {
    expect(
        &tbl(&[
            tr(&[r#"{{#each items scope="table"}}{{a}}"#]),
            tr(&["x{{/each}}"]),
        ]),
        r#"
S "<doc>"
#each items [table]
  S "<w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = a
  S "</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">x</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"
/each
S "</doc>"
"#,
    );
}

// ---------- content controls are transparent ----------

#[test]
fn table_inside_a_locked_content_control_with_marker_rows() {
    expect(
        &sdt(&tbl(&[
            tr(&["{{#each items}}"]),
            tr(&["{{name}}"]),
            tr(&["{{/each}}"]),
        ])),
        r#"
S "<doc><w:sdt><w:sdtPr><w:lock w:val=\"sdtContentLocked\"/></w:sdtPr><w:sdtContent><w:tbl>"
#each items [row]
  S "<w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:tc></w:tr>"
/each
S "</w:tbl></w:sdtContent></w:sdt></doc>"
"#,
    );
}

#[test]
fn tags_around_a_content_control_repeat_it() {
    expect(
        &[p("{{#each items}}"), sdt(&p("{{name}}")), p("{{/each}}")].concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:sdt><w:sdtPr><w:lock w:val=\"sdtContentLocked\"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p></w:sdtContent></w:sdt>"
/each
S "</doc>"
"#,
    );
}

#[test]
fn marker_inside_a_content_control_drops_the_control() {
    expect(
        &[sdt(&p("{{#each items}}")), p("{{name}}"), p("{{/each}}")].concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p>"
/each
S "</doc>"
"#,
    );
}

// ---------- conditions and else ----------

#[test]
fn if_else_if_else_over_paragraphs() {
    expect(
        &[
            p("{{#if a}}"),
            p("A"),
            p("{{else if b}}"),
            p("B"),
            p("{{else}}"),
            p("C"),
            p("{{/if}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#if a [paragraph]
  S "<w:p><w:r><w:t>A</w:t></w:r></w:p>"
elif b
  S "<w:p><w:r><w:t>B</w:t></w:r></w:p>"
else
  S "<w:p><w:r><w:t>C</w:t></w:r></w:p>"
/if
S "</doc>"
"#,
    );
}

#[test]
fn inline_if_else_and_unless() {
    expect(
        &p("{{#if paid}}Paid{{else}}Unpaid{{/if}} {{#unless late}}on time{{/unless}}"),
        r#"
S "<doc><w:p><w:r><w:t xml:space=\"preserve\">"
#if paid [inline]
  S "Paid"
else
  S "Unpaid"
/if
S " "
#if (not late) [inline]
  S "on time"
/if
S "</w:t></w:r></w:p></doc>"
"#,
    );
}

#[test]
fn each_with_else_for_empty_lists() {
    expect(
        &[
            p("{{#each items}}"),
            p("{{name}}"),
            p("{{else}}"),
            p("None"),
            p("{{/each}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  S "</w:t></w:r></w:p>"
else
  S "<w:p><w:r><w:t>None</w:t></w:r></w:p>"
/each
S "</doc>"
"#,
    );
}

// ---------- nesting ----------

#[test]
fn inline_block_nested_in_paragraph_loop() {
    expect(
        &[
            p("{{#each items}}"),
            p("{{name}}{{#if vip}} (VIP){{/if}}"),
            p("{{/each}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#each items [paragraph]
  S "<w:p><w:r><w:t xml:space=\"preserve\">"
  = name
  #if vip [inline]
    S " (VIP)"
  /if
  S "</w:t></w:r></w:p>"
/each
S "</doc>"
"#,
    );
}

#[test]
fn blocks_sharing_marker_paragraphs_nest_by_tag_order() {
    expect(
        &[
            p("{{#if a}}{{#each items}}"),
            p("{{name}}"),
            p("{{/each}}{{/if}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#if a [paragraph]
  #each items [paragraph]
    S "<w:p><w:r><w:t xml:space=\"preserve\">"
    = name
    S "</w:t></w:r></w:p>"
  /each
/if
S "</doc>"
"#,
    );
}

#[test]
fn consecutive_blocks_sharing_one_marker_paragraph() {
    expect(
        &[
            p("{{#if a}}"),
            p("A"),
            p("{{/if}}{{#if b}}"),
            p("B"),
            p("{{/if}}"),
        ]
        .concat(),
        r#"
S "<doc>"
#if a [paragraph]
  S "<w:p><w:r><w:t>A</w:t></w:r></w:p>"
/if
#if b [paragraph]
  S "<w:p><w:r><w:t>B</w:t></w:r></w:p>"
/if
S "</doc>"
"#,
    );
}

// ---------- control-only paragraphs ----------

#[test]
fn comment_only_paragraph_is_dropped() {
    expect(
        &[p("{{! note for authors }}"), p("x")].concat(),
        r#"
S "<doc><w:p><w:r><w:t>x</w:t></w:r></w:p></doc>"
"#,
    );
}

#[test]
fn a_cell_keeps_its_last_paragraph() {
    expect(
        &tbl(&[tr(&["{{! note }}"])]),
        r#"
S "<doc><w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space=\"preserve\"></w:t></w:r></w:p></w:tc></w:tr></w:tbl></doc>"
"#,
    );
}

// ---------- E005 ----------

fn assert_e005(body: &str, fragment: &str) {
    let errors = errors(body);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("E005 ") && errors[0].contains(fragment),
        "{errors:?} should mention {fragment:?}"
    );
}

#[test]
fn opened_in_a_table_closed_outside_is_e005() {
    assert_e005(
        &[tbl(&[tr(&["{{#each items}}"])]), p("{{/each}}")].concat(),
        "table",
    );
}

#[test]
fn blocks_in_two_tables_are_e005() {
    assert_e005(
        &[tbl(&[tr(&["{{#each a}}"])]), tbl(&[tr(&["{{/each}}"])])].concat(),
        "table",
    );
}

#[test]
fn inline_block_crossing_a_hyperlink_is_e005() {
    assert_e005(
        "<w:p><w:hyperlink><w:r><w:t>{{#if a}}x</w:t></w:r></w:hyperlink><w:r><w:t>y{{/if}}</w:t></w:r></w:p>",
        "hyperlink",
    );
}

#[test]
fn explicit_row_scope_outside_a_table_is_e005() {
    assert_e005(
        &[p(r#"{{#each items scope="row"}}"#), p("{{/each}}")].concat(),
        "row",
    );
}

#[test]
fn explicit_inline_scope_across_paragraphs_is_e005() {
    assert_e005(
        &[p(r#"{{#each a scope="inline"}}"#), p("{{/each}}")].concat(),
        "same paragraph",
    );
}

#[test]
fn section_scope_without_a_section_break_is_e005() {
    assert_e005(
        &[p(r#"{{#each items scope="section"}}"#), p("{{/each}}")].concat(),
        "needs a section break",
    );
}

#[test]
fn else_sharing_a_paragraph_with_text_is_e005() {
    assert_e005(
        &[
            p("{{#if a}}"),
            p("A"),
            p("x {{else}}"),
            p("B"),
            p("{{/if}}"),
        ]
        .concat(),
        "alone",
    );
}

// ---------- every IR expands to well-formed XML ----------

/// Loops twice, first branch of every condition, `X` for values.
fn expand(nodes: &[bloomcast_core::ir::Node], out: &mut Vec<u8>) {
    use bloomcast_core::ir::Node;
    for node in nodes {
        match node {
            Node::Static(bytes) => out.extend_from_slice(bytes),
            Node::Output { .. } | Node::Image { .. } | Node::RichText { .. } => out.push(b'X'),
            Node::Each { body, empty, .. } => {
                expand(body, out);
                expand(body, out);
                expand(empty, out);
            }
            Node::If {
                branches,
                otherwise,
                ..
            } => {
                branches.iter().for_each(|b| expand(&b.body, out));
                expand(otherwise, out);
            }
        }
    }
}

fn well_formed(xml: &[u8]) -> Result<(), String> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    reader.config_mut().check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[test]
fn every_scope_expands_to_well_formed_xml() {
    let bodies = [
        p("A {{#each items}}[{{name}}]{{/each}} B"),
        [
            p("{{#each items}}"),
            p("Item {{name}}"),
            p("{{else}}"),
            p("none"),
            p("{{/each}}"),
        ]
        .concat(),
        tbl(&[
            tr(&["Header"]),
            tr(&["{{#each items}}"]),
            tr(&["{{name}}"]),
            tr(&["{{/each}}"]),
        ]),
        tbl(&[tr(&["{{#each items}}{{a}}"]), tr(&["{{b}}{{/each}}"])]),
        [
            p("{{#each items}}"),
            tbl(&[tr(&["{{name}}"])]),
            p("{{/each}}"),
        ]
        .concat(),
        sdt(&tbl(&[
            tr(&["{{#each items}}"]),
            tr(&["{{name}}"]),
            tr(&["{{/each}}"]),
        ])),
        [sdt(&p("{{#each items}}")), p("{{name}}"), p("{{/each}}")].concat(),
        [
            p("{{#if a}}{{#each items}}"),
            p("{{name}}{{#if vip}} (VIP){{/if}}"),
            p("{{/each}}{{/if}}"),
        ]
        .concat(),
        tbl(&[
            tr(&[r#"{{#each items scope="table"}}{{a}}"#]),
            tr(&["x{{/each}}"]),
        ]),
    ];
    for body in bodies {
        let xml = format!("{HEAD}{body}{TAIL}");
        let delimiters = Delimiters::default();
        let normalized = normalize_part("word/document.xml", xml.as_bytes(), &delimiters).unwrap();
        let parsed = parse_part(&normalized, &delimiters, BUILTIN_FORMATTERS);
        let nodes = build_part(&normalized, &parsed).unwrap();
        let mut out = Vec::new();
        expand(&nodes, &mut out);
        assert_eq!(
            well_formed(&out),
            Ok(()),
            "{}",
            String::from_utf8_lossy(&out)
        );
    }
}

#[test]
fn explicit_paragraph_scope_on_a_condition_inside_a_cell() {
    let cell = format!(
        "<w:tc>{}{}{}{}</w:tc>",
        p("Always"),
        p(r#"{{#if a scope="paragraph"}}"#),
        p("Sometimes"),
        p("{{/if}}")
    );
    let out = ir(&tbl(&[format!("<w:tr>{cell}</w:tr>")]));
    assert!(out.contains("#if a [paragraph]"), "{out}");
    assert!(!out.contains("[row]"), "{out}");
}
