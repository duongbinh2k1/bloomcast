//! Rendering (S5): data into IR, XML escaping, loops, conditions, ID fixups,
//! empty cells/tables. Each test renders a `<w:body>` and compares the body XML.

use bloomcast_core::Options;
use bloomcast_core::ir::build_part;
use bloomcast_core::normalize::{Delimiters, normalize_part};
use bloomcast_core::render::render_part;
use bloomcast_core::syntax::{BUILTIN_FORMATTERS, parse_part};
use serde_json::{Value, json};

const HEAD: &str = concat!(
    r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
    r#" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#,
    r#" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">"#,
    "<w:body>"
);
const TAIL: &str = "</w:body></w:document>";

fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// `<w:p>` as rendered: every `w:t` that held a tag is space-preserved.
fn rp(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn tc(paragraphs: &[String]) -> String {
    format!("<w:tc>{}</w:tc>", paragraphs.concat())
}

fn tr(cells: &[String]) -> String {
    format!("<w:tr>{}</w:tr>", cells.concat())
}

fn tbl(rows: &[String]) -> String {
    format!("<w:tbl>{}</w:tbl>", rows.concat())
}

struct Output {
    body: String,
    warnings: Vec<String>,
}

fn try_render(body: &str, data: &Value, strict: bool) -> Result<Output, Vec<String>> {
    let xml = format!("{HEAD}{body}{TAIL}");
    let delimiters = Delimiters::default();
    let normalized = normalize_part("word/document.xml", xml.as_bytes(), &delimiters).unwrap();
    let parsed = parse_part(&normalized, &delimiters, BUILTIN_FORMATTERS);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let nodes = build_part(&normalized, &parsed).unwrap();
    let to_strings = |d: &[bloomcast_core::Diagnostic]| d.iter().map(ToString::to_string).collect();
    let (bytes, warnings) = render_part(
        "word/document.xml",
        &nodes,
        data,
        &Options {
            strict,
            ..Options::default()
        },
    )
    .map_err(|e| to_strings(&e))?;
    let text = String::from_utf8(bytes).unwrap();
    let inner = text
        .strip_prefix(HEAD)
        .and_then(|t| t.strip_suffix(TAIL))
        .unwrap_or_else(|| panic!("body wrapper changed: {text}"));
    Ok(Output {
        body: inner.to_string(),
        warnings: to_strings(&warnings),
    })
}

fn render(body: &str, data: Value) -> String {
    let output = try_render(body, &data, false).unwrap();
    assert!(output.warnings.is_empty(), "{:?}", output.warnings);
    output.body
}

// ---------- values ----------

#[test]
fn values_are_escaped_and_typed() {
    let body = p("{{a}}|{{n}}|{{f}}|{{b}}|{{z}}");
    let data = json!({"a": "A & <B> \"q\"", "n": 1500, "f": 1.5, "b": true, "z": null});
    assert_eq!(
        render(&body, data),
        rp("A &amp; &lt;B&gt; \"q\"|1500|1.5|true|")
    );
}

#[test]
fn newlines_and_tabs_become_breaks_and_tabs() {
    let out = render(&p("{{a}}"), json!({"a": "x\ny\tz"}));
    assert_eq!(
        out,
        rp(r#"x</w:t><w:br/><w:t xml:space="preserve">y</w:t><w:tab/><w:t xml:space="preserve">z"#)
    );
}

#[test]
fn text_is_nfc_normalized_and_control_characters_dropped() {
    assert_eq!(
        render(&p("{{a}}"), json!({"a": "e\u{301}\u{7}!"})),
        rp("\u{e9}!")
    );
}

#[test]
fn missing_field_is_empty_with_a_warning_in_lenient_mode() {
    let out = try_render(&p("[{{customer.name}}]"), &json!({"customer": {}}), false).unwrap();
    assert_eq!(out.body, rp("[]"));
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].starts_with("W101 "), "{:?}", out.warnings);
    assert!(
        out.warnings[0].contains("customer.name"),
        "{:?}",
        out.warnings
    );
}

#[test]
fn missing_field_is_an_error_in_strict_mode() {
    let errors = try_render(&p("{{customer.name}}"), &json!({}), true)
        .err()
        .unwrap();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("E011 "), "{errors:?}");
}

#[test]
fn coalesce_and_conditions_do_not_warn_about_missing_fields() {
    let body = p(r#"{{note ?? "none"}}{{#if flag}}!{{/if}}"#);
    assert_eq!(render(&body, json!({})), rp("none"));
}

#[test]
fn object_output_is_a_type_warning() {
    let out = try_render(&p("{{a}}"), &json!({"a": {"b": 1}}), false).unwrap();
    assert_eq!(out.body, rp(""));
    assert!(out.warnings[0].starts_with("W102 "), "{:?}", out.warnings);
}

#[test]
fn simple_formatters() {
    let body = p(r#"{{a | upper}}|{{a | lower}}|{{b | trim}}|{{c | default:"-"}}|{{d | title}}"#);
    let data = json!({"a": "Đà Nẵng", "b": "  x  ", "c": "", "d": "nguyễn văn a"});
    assert_eq!(render(&body, data), rp("ĐÀ NẴNG|đà nẵng|x|-|Nguyễn Văn A"));
}

// ---------- loops ----------

#[test]
fn inline_loop_with_helper_variables() {
    let body = p(
        "{{#each xs}}{{@index}}{{@number}}{{#if @first}}F{{/if}}{{#if @last}}L{{/if}}/{{@length}}:{{name}};{{/each}}",
    );
    let data = json!({"xs": [{"name": "a"}, {"name": "b"}]});
    assert_eq!(render(&body, data), rp("01F/2:a;12L/2:b;"));
}

#[test]
fn loop_aliases_parent_and_root() {
    let body = p("{{#each xs as |x i|}}{{i}}={{x.v}}@{{../c}}{{@root.c}};{{/each}}");
    let data = json!({"c": "C", "xs": [{"v": 1}, {"v": 2}]});
    assert_eq!(render(&body, data), rp("0=1@CC;1=2@CC;"));
}

#[test]
fn nested_loops_reach_outer_aliases() {
    let body = p(
        "{{#each gs as |g|}}{{#each g.xs}}{{g.n}}{{this_is_missing ?? \"\"}}{{v}},{{/each}}{{/each}}",
    );
    let data =
        json!({"gs": [{"n": "A", "xs": [{"v": 1}, {"v": 2}]}, {"n": "B", "xs": [{"v": 3}]}]});
    assert_eq!(render(&body, data), rp("A1,A2,B3,"));
}

#[test]
fn paragraph_loop_and_empty_branch() {
    let body = [
        p("{{#each xs as |x|}}"),
        p("- {{x}}"),
        p("{{else}}"),
        p("none"),
        p("{{/each}}"),
    ]
    .concat();
    assert_eq!(
        render(&body, json!({"xs": ["a", "b"]})),
        [rp("- a"), rp("- b")].concat()
    );
    assert_eq!(render(&body, json!({"xs": []})), p("none"));
    assert_eq!(render(&body, json!({"xs": null})), p("none"));
}

#[test]
fn loop_over_a_non_list_warns_and_renders_nothing() {
    let body = p("[{{#each xs}}x{{/each}}]");
    let out = try_render(&body, &json!({"xs": {"a": 1}}), false).unwrap();
    assert_eq!(out.body, rp("[]"));
    assert!(out.warnings[0].starts_with("W102 "), "{:?}", out.warnings);
    let errors = try_render(&body, &json!({"xs": 3}), true).err().unwrap();
    assert!(errors[0].starts_with("E011 "), "{errors:?}");
}

#[test]
fn row_loop_repeats_rows() {
    let header = tr(&[tc(&[p("Name")])]);
    let body = tbl(&[
        header.clone(),
        tr(&[tc(&[p("{{#each xs}}{{n}}")]), tc(&[p("{{v}}{{/each}}")])]),
    ]);
    let out = render(
        &body,
        json!({"xs": [{"n": "a", "v": 1}, {"n": "b", "v": 2}]}),
    );
    let row = |n: &str, v: &str| tr(&[tc(&[rp(n)]), tc(&[rp(v)])]);
    assert_eq!(out, tbl(&[header, row("a", "1"), row("b", "2")]));
}

#[test]
fn table_left_without_rows_is_removed() {
    let body = [
        tbl(&[
            tr(&[tc(&[p("{{#each xs}}")])]),
            tr(&[tc(&[p("{{n}}")])]),
            tr(&[tc(&[p("{{/each}}")])]),
        ]),
        p("after"),
    ]
    .concat();
    assert_eq!(render(&body, json!({"xs": []})), p("after"));
}

#[test]
fn cell_left_without_paragraphs_gets_an_empty_one() {
    let cell = tc(&[
        p(r#"{{#each xs scope="paragraph"}}"#),
        p("{{n}}"),
        p("{{/each}}"),
    ]);
    let body = tbl(&[tr(&[cell])]);
    let out = render(&body, json!({"xs": []}));
    assert_eq!(out, tbl(&[tr(&["<w:tc><w:p/></w:tc>".to_string()])]));
    let out = render(&body, json!({"xs": [{"n": 1}]}));
    assert_eq!(out, tbl(&[tr(&[tc(&[rp("1")])])]));
}

#[test]
fn cell_ending_with_a_table_gets_a_paragraph_after_it() {
    let inner = tbl(&[tr(&[tc(&[p("x")])])]);
    let cell = tc(&[
        inner.clone(),
        p(r#"{{#each xs scope="paragraph"}}"#),
        p("y"),
        p("{{/each}}"),
    ]);
    let out = render(&tbl(&[tr(&[cell])]), json!({"xs": []}));
    assert_eq!(out, tbl(&[tr(&[tc(&[inner, "<w:p/>".to_string()])])]));
}

// ---------- conditions ----------

#[test]
fn conditions_and_truthiness() {
    let body = p(concat!(
        r#"{{#if a > 2 and s == "x"}}1{{/if}}"#,
        r#"{{#if not empty}}2{{/if}}"#,
        r#"{{#if zero or blank}}3{{else}}4{{/if}}"#,
        r#"{{#unless list}}5{{/unless}}"#,
        r#"{{#if s &lt; "y"}}6{{/if}}"#,
        r#"{{#if a == "3"}}7{{/if}}"#,
        r#"{{#if a == 3.0}}8{{/if}}"#,
        r#"{{#if missing == null}}9{{/if}}"#,
        r#"{{#if obj}}A{{/if}}"#,
    ));
    let data =
        json!({"a": 3, "s": "x", "empty": [], "zero": 0, "blank": "", "list": [], "obj": {}});
    // `a == "3"` is false: a number never equals a string.
    assert_eq!(render(&body, data), rp("1245689A"));
}

#[test]
fn else_if_chain_over_paragraphs() {
    let body = [
        p("{{#if t == 1}}"),
        p("one"),
        p("{{else if t == 2}}"),
        p("two"),
        p("{{else}}"),
        p("other"),
        p("{{/if}}"),
    ]
    .concat();
    assert_eq!(render(&body, json!({"t": 2})), p("two"));
    assert_eq!(render(&body, json!({"t": 5})), p("other"));
}

// ---------- unique IDs in repeated content ----------

fn values_of(xml: &str, attribute: &str) -> Vec<String> {
    xml.split(&format!(" {attribute}=\""))
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().to_string())
        .collect()
}

fn assert_distinct(values: &[String]) {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), values.len(), "duplicates in {values:?}");
}

#[test]
fn repeated_content_gets_unique_ids() {
    let item = concat!(
        r#"<w:p w14:paraId="1A2B3C4D" w14:textId="77777777"><w:bookmarkStart w:id="3" w:name="Mark"/>"#,
        r#"<w:r><w:t>{{v}}</w:t></w:r><w:bookmarkEnd w:id="3"/>"#,
        r#"<w:r><w:drawing><wp:inline><wp:docPr id="5" name="Picture 5"/></wp:inline></w:drawing></w:r></w:p>"#
    );
    let body = [
        r#"<w:p w14:paraId="00000001"><w:r><w:t>{{#each xs}}</w:t></w:r></w:p>"#,
        item,
        r#"<w:p><w:r><w:t>{{/each}}</w:t></w:r></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="4" w:name="Other"/><w:bookmarkEnd w:id="4"/></w:p>"#,
    ]
    .concat();
    let out = render(&body, json!({"xs": [{"v": 1}, {"v": 2}, {"v": 3}]}));
    for attribute in ["w14:paraId", "w14:textId", "id", "w:name"] {
        assert_distinct(&values_of(&out, attribute));
    }
    let starts: Vec<String> = out
        .split("<w:bookmarkStart w:id=\"")
        .skip(1)
        .map(|r| r.split('"').next().unwrap().to_string())
        .collect();
    let ends: Vec<String> = out
        .split("<w:bookmarkEnd w:id=\"")
        .skip(1)
        .map(|r| r.split('"').next().unwrap().to_string())
        .collect();
    assert_eq!(starts.len(), 4);
    assert_eq!(starts, ends, "each bookmarkEnd follows its own start");
    assert_distinct(&starts);
    assert!(
        out.contains(r#"w14:paraId="1A2B3C4D""#),
        "first copy keeps its ID"
    );
    assert!(out.contains(r#"w:name="Mark""#));
}

#[test]
fn condition_with_paragraph_scope_inside_a_cell_keeps_the_row() {
    let cell = tc(&[
        p("Always"),
        p(r#"{{#unless a scope="paragraph"}}"#),
        p("Sometimes"),
        p("{{/unless}}"),
    ]);
    let body = tbl(&[tr(&[cell])]);
    assert_eq!(
        render(&body, json!({"a": true})),
        tbl(&[tr(&[tc(&[p("Always")])])])
    );
    assert_eq!(
        render(&body, json!({"a": false})),
        tbl(&[tr(&[tc(&[p("Always"), p("Sometimes")])])])
    );
}

// ---------- formatters ----------

#[test]
fn locale_formatters_render() {
    let body = p(
        r#"{{total | money}} ({{total | words:"vi":"đồng"}}) {{day | date:"[ngày] D [tháng] M [năm] YYYY"}}"#,
    );
    let data = json!({"total": 51500000, "day": "2026-12-12"});
    assert_eq!(
        render(&body, data),
        rp("51.500.000 ₫ (Năm mươi mốt triệu năm trăm nghìn đồng) ngày 12 tháng 12 năm 2026")
    );
}

#[test]
fn wrong_formatter_input_prints_the_value_with_a_warning() {
    let out = try_render(&p("{{x | money}}"), &json!({"x": "n/a"}), false).unwrap();
    assert_eq!(out.body, rp("n/a"));
    assert!(out.warnings[0].starts_with("W102 "), "{:?}", out.warnings);
    assert!(out.warnings[0].contains("money"), "{:?}", out.warnings);
    let errors = try_render(&p("{{x | money}}"), &json!({"x": "n/a"}), true)
        .err()
        .unwrap();
    assert!(errors[0].starts_with("E011 "), "{errors:?}");
}

#[test]
fn whole_number_literals_work_as_formatter_counts() {
    let body = p(r#"{{n | number:2}}|{{s | truncate:3}}|{{#if n == 1234.5}}eq{{/if}}"#);
    assert_eq!(
        render(&body, json!({"n": 1234.5, "s": "abcdef"})),
        rp("1.234,50|abc…|eq")
    );
}

#[test]
fn pagebreak_breaks_the_page_in_place() {
    let body = format!(
        "{}{}",
        p("Before{{pagebreak}}after"),
        p("{{#each items}}{{name}}{{pagebreak}}{{/each}}")
    );
    let out = render(&body, json!({"items": [{"name": "A"}, {"name": "B"}]}));
    let br = r#"</w:t><w:br w:type="page"/><w:t xml:space="preserve">"#;
    assert_eq!(
        out,
        format!(
            "{}{}",
            rp(&format!("Before{br}after")),
            rp(&format!("A{br}B{br}"))
        )
    );
}

#[test]
fn a_field_named_pagebreak_is_still_reachable() {
    let out = render(
        &p("{{@root.pagebreak}} {{pagebreak | upper}}"),
        json!({"pagebreak": "x"}),
    );
    assert_eq!(out, rp("x X"));
}

// ---------- sections ----------

const SECT: &str = r#"<w:pPr><w:sectPr><w:type w:val="nextPage"/></w:sectPr></w:pPr>"#;

/// A paragraph carrying a section break, with `text`.
fn sp(text: &str) -> String {
    format!("<w:p>{SECT}<w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn a_control_paragraph_holding_a_section_break_keeps_the_break() {
    let body = [p("{{#if a}}"), p("A"), sp("{{/if}}"), p("After")].concat();
    let kept = format!(r#"<w:p>{SECT}<w:r><w:t xml:space="preserve"></w:t></w:r></w:p>"#);
    assert_eq!(
        render(&body, json!({"a": true})),
        [p("A"), kept.clone(), p("After")].concat()
    );
    // The break is the template's, not the block's: it stays when hidden.
    assert_eq!(
        render(&body, json!({"a": false})),
        [kept, p("After")].concat()
    );
}

#[test]
fn section_scope_repeats_paragraphs_ending_in_a_section_break() {
    let body = [
        p(r#"{{#each letters scope="section"}}"#),
        p("Dear {{name}}"),
        sp("{{/each}}"),
        p("End"),
    ]
    .concat();
    let brk = format!(r#"<w:p>{SECT}<w:r><w:t xml:space="preserve"></w:t></w:r></w:p>"#);
    assert_eq!(
        render(&body, json!({"letters": [{"name": "A"}, {"name": "B"}]})),
        [rp("Dear A"), brk.clone(), rp("Dear B"), brk, p("End")].concat()
    );
    // Same with the break on the last content paragraph.
    let body = [
        p(r#"{{#each letters scope="section"}}"#),
        format!("<w:p>{SECT}<w:r><w:t>Dear {{{{name}}}}</w:t></w:r></w:p>"),
        p("{{/each}}"),
    ]
    .concat();
    let dear = |n: &str| {
        format!(r#"<w:p>{SECT}<w:r><w:t xml:space="preserve">Dear {n}</w:t></w:r></w:p>"#)
    };
    assert_eq!(
        render(&body, json!({"letters": [{"name": "A"}, {"name": "B"}]})),
        [dear("A"), dear("B")].concat()
    );
}

#[test]
fn section_scope_without_a_closing_section_break_is_e005() {
    let errors = compile_errors(
        &[
            p(r#"{{#each letters scope="section"}}"#),
            p("Dear {{name}}"),
            p("{{/each}}"),
        ]
        .concat(),
    );
    assert!(
        errors[0].starts_with("E005") && errors[0].contains("section break"),
        "{errors:?}"
    );
    let in_table = compile_errors(&tbl(&[tr(&[tc(&[
        p(r#"{{#each l scope="section"}}"#),
        sp("{{/each}}"),
    ])])]));
    assert!(in_table[0].starts_with("E005"), "{in_table:?}");
}

fn compile_errors(body: &str) -> Vec<String> {
    let xml = format!("{HEAD}{body}{TAIL}");
    let delimiters = Delimiters::default();
    let normalized = normalize_part("word/document.xml", xml.as_bytes(), &delimiters).unwrap();
    let parsed = parse_part(&normalized, &delimiters, BUILTIN_FORMATTERS);
    build_part(&normalized, &parsed)
        .map(|_| Vec::new())
        .unwrap_or_else(|e| e.iter().map(ToString::to_string).collect())
}

#[test]
fn loops_stop_past_a_million_items() {
    // Three loops over the same 200 items would go through 8 million.
    let body = p("{{#each a}}{{#each ../a}}{{#each ../../a}}.{{/each}}{{/each}}{{/each}}");
    let data = json!({ "a": vec![0; 200] });
    let errors = try_render(&body, &data, false)
        .err()
        .expect("stopped with an error");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("E007") && e.contains("1000000 items")),
        "{errors:?}"
    );
    // A loop within the budget is untouched.
    let data = json!({ "a": vec![0; 20] });
    assert_eq!(
        try_render(&body, &data, false)
            .unwrap()
            .body
            .matches('.')
            .count(),
        8000
    );
}
