//! Run normalization (S2): tags split across runs are merged into the first run,
//! everything else stays byte-identical.

use bloomcast_core::normalize::{Delimiters, NormalizedPart, SpanKind, normalize_part};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn doc(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W}><w:body>{body}</w:body></w:document>"#
    )
}

fn norm_with(body: &str, delimiters: &Delimiters) -> (String, NormalizedPart) {
    let input = doc(body);
    let part = normalize_part("word/document.xml", input.as_bytes(), delimiters).unwrap();
    (input, part)
}

fn norm(body: &str) -> (String, NormalizedPart) {
    norm_with(body, &Delimiters::default())
}

/// The `<w:body>` content of the output.
fn out_body(part: &NormalizedPart) -> String {
    let xml = String::from_utf8(part.xml.clone()).unwrap();
    let start = xml.find("<w:body>").unwrap() + "<w:body>".len();
    let end = xml.find("</w:body>").unwrap();
    xml[start..end].to_string()
}

fn codes(part: &NormalizedPart) -> Vec<&str> {
    part.diagnostics.iter().map(|d| d.code).collect()
}

/// Every span's byte range must point at its own text in the output XML.
fn assert_ranges(part: &NormalizedPart) {
    for span in &part.spans {
        let raw = std::str::from_utf8(&part.xml[span.range.clone()]).unwrap();
        let decoded = raw
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        assert_eq!(decoded, span.text, "span range points at {raw:?}");
    }
}

const BOLD: &str = "<w:rPr><w:b/></w:rPr>";

// ---------- untouched input ----------

#[test]
fn tag_inside_one_run_leaves_xml_unchanged() {
    let (input, part) = norm(
        r#"<w:p><w:r w:rsidR="00A1"><w:t xml:space="preserve">Dear {{name}}, hi</w:t></w:r></w:p>"#,
    );
    assert_eq!(part.xml, input.as_bytes());
    assert_eq!(part.spans.len(), 1);
    assert_eq!(part.spans[0].kind, SpanKind::Tag);
    assert_eq!(part.spans[0].text, "{{name}}");
    assert_eq!(part.spans[0].location.paragraph, 1);
    assert!(part.diagnostics.is_empty());
    assert_ranges(&part);
}

#[test]
fn lone_braces_are_plain_text() {
    let (input, part) = norm(
        "<w:p><w:r><w:t>a { b } c }} d</w:t></w:r><w:r><w:t>{</w:t></w:r><w:r><w:t>x</w:t></w:r></w:p>",
    );
    assert_eq!(part.xml, input.as_bytes());
    assert!(part.spans.is_empty());
    assert!(part.diagnostics.is_empty());
}

#[test]
fn opener_is_never_merged_across_paragraphs() {
    let (input, part) =
        norm("<w:p><w:r><w:t>a {</w:t></w:r></w:p><w:p><w:r><w:t>{b}}</w:t></w:r></w:p>");
    assert_eq!(part.xml, input.as_bytes());
    assert!(part.spans.is_empty());
}

// ---------- merging ----------

#[test]
fn merges_tag_split_by_rsid_into_first_run_and_drops_emptied_runs() {
    let (_, part) = norm(
        r#"<w:p><w:r w:rsidR="1"><w:t xml:space="preserve">Dear {{cust</w:t></w:r><w:r w:rsidR="2"><w:t>omer_na</w:t></w:r><w:r w:rsidR="3"><w:t>me}}, hi</w:t></w:r></w:p>"#,
    );
    assert_eq!(
        out_body(&part),
        r#"<w:p><w:r w:rsidR="1"><w:t xml:space="preserve">Dear {{customer_name}}</w:t></w:r><w:r w:rsidR="3"><w:t>, hi</w:t></w:r></w:p>"#
    );
    assert_eq!(part.spans[0].text, "{{customer_name}}");
    assert!(part.diagnostics.is_empty());
    assert_ranges(&part);
}

#[test]
fn removes_proof_errors_inside_a_tag_but_keeps_those_outside() {
    let (_, part) = norm(
        r#"<w:p><w:proofErr w:type="spellStart"/><w:r><w:t>Helo</w:t></w:r><w:proofErr w:type="spellEnd"/><w:r><w:t xml:space="preserve"> {{</w:t></w:r><w:proofErr w:type="spellStart"/><w:r><w:t>name</w:t></w:r><w:proofErr w:type="spellEnd"/><w:r><w:t>}}</w:t></w:r></w:p>"#,
    );
    assert_eq!(
        out_body(&part),
        r#"<w:p><w:proofErr w:type="spellStart"/><w:r><w:t>Helo</w:t></w:r><w:proofErr w:type="spellEnd"/><w:r><w:t xml:space="preserve"> {{name}}</w:t></w:r></w:p>"#
    );
}

#[test]
fn keeps_bookmarks_inside_a_tag() {
    let (_, part) = norm(
        r#"<w:p><w:r><w:t>{{a</w:t></w:r><w:bookmarkStart w:id="0" w:name="x"/><w:r><w:t>b}}</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
    );
    assert_eq!(
        out_body(&part),
        r#"<w:p><w:r><w:t>{{ab}}</w:t></w:r><w:bookmarkStart w:id="0" w:name="x"/><w:bookmarkEnd w:id="0"/></w:p>"#
    );
}

#[test]
fn two_tags_sharing_runs_each_end_up_in_one_run() {
    let (_, part) = norm(
        "<w:p><w:r><w:t>{{a</w:t></w:r><w:r><w:t>}} and {{b</w:t></w:r><w:r><w:t>}}</w:t></w:r></w:p>",
    );
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t>{{a}}</w:t></w:r><w:r><w:t xml:space=\"preserve\"> and {{b}}</w:t></w:r></w:p>"
    );
    let texts: Vec<&str> = part.spans.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["{{a}}", "{{b}}"]);
    assert_ranges(&part);
}

#[test]
fn adds_space_preserve_when_rewritten_text_has_edge_whitespace() {
    let (_, part) = norm("<w:p><w:r><w:t> x{{</w:t></w:r><w:r><w:t>y}}</w:t></w:r></w:p>");
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t xml:space=\"preserve\"> x{{y}}</w:t></w:r></w:p>"
    );
}

#[test]
fn keeps_run_that_still_has_other_content() {
    let (_, part) = norm("<w:p><w:r><w:t>{{a</w:t></w:r><w:r><w:t>}}</w:t><w:tab/></w:r></w:p>");
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t>{{a}}</w:t></w:r><w:r><w:t></w:t><w:tab/></w:r></w:p>"
    );
}

#[test]
fn handles_entities_in_text() {
    let (_, part) =
        norm("<w:p><w:r><w:t>a &amp; {{x &gt;</w:t></w:r><w:r><w:t> 1}} &#x41;</w:t></w:r></w:p>");
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t>a &amp; {{x &gt; 1}}</w:t></w:r><w:r><w:t xml:space=\"preserve\"> A</w:t></w:r></w:p>"
    );
    assert_eq!(part.spans[0].text, "{{x > 1}}");
    assert_ranges(&part);
}

#[test]
fn quoted_closer_does_not_end_the_tag() {
    let (_, part) =
        norm(r#"<w:p><w:r><w:t>{{x ?? "}}</w:t></w:r><w:r><w:t>" }} tail</w:t></w:r></w:p>"#);
    assert_eq!(part.spans[0].text, r#"{{x ?? "}}" }}"#);
    assert!(part.diagnostics.is_empty());
}

#[test]
fn tag_inside_a_textbox_is_normalized_in_its_own_paragraph() {
    let (_, part) = norm(
        "<w:p><w:r><w:t>out</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>{{in</w:t></w:r><w:r><w:t>ner}}</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:p>",
    );
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t>out</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>{{inner}}</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:p>"
    );
    assert_eq!(part.spans[0].location.paragraph, 2);
}

#[test]
fn custom_delimiters() {
    let (_, part) = norm_with(
        "<w:p><w:r><w:t>{{x}} [[na</w:t></w:r><w:r><w:t>me]]</w:t></w:r></w:p>",
        &Delimiters::new("[[", "]]").unwrap(),
    );
    assert_eq!(
        out_body(&part),
        "<w:p><w:r><w:t>{{x}} [[name]]</w:t></w:r></w:p>"
    );
    assert_eq!(part.spans.len(), 1);
}

#[test]
fn rejects_bad_delimiters() {
    assert!(Delimiters::new("", "}}").is_err());
    assert!(Delimiters::new("%%", "%%").is_err());
}

// ---------- escapes ----------

#[test]
fn escaped_opener_is_an_escape_span_not_a_tag() {
    let (input, part) = norm(r"<w:p><w:r><w:t>show \{{literal}}</w:t></w:r></w:p>");
    assert_eq!(part.xml, input.as_bytes());
    assert_eq!(part.spans.len(), 1);
    assert_eq!(part.spans[0].kind, SpanKind::Escape);
    assert_eq!(part.spans[0].text, r"\{{");
    assert_ranges(&part);
}

#[test]
fn escape_split_across_runs_is_merged() {
    let (_, part) = norm(r"<w:p><w:r><w:t>a \</w:t></w:r><w:r><w:t>{{b}}</w:t></w:r></w:p>");
    assert_eq!(
        out_body(&part),
        r"<w:p><w:r><w:t>a \{{</w:t></w:r><w:r><w:t>b}}</w:t></w:r></w:p>"
    );
    assert_eq!(part.spans[0].kind, SpanKind::Escape);
    assert_ranges(&part);
}

// ---------- formatting differences (W103) ----------

#[test]
fn warns_w103_when_runs_differ_in_formatting_and_keeps_first() {
    let (_, part) = norm(&format!(
        "<w:p><w:r><w:t>{{{{</w:t></w:r><w:r>{BOLD}<w:t>name}}}}</w:t></w:r></w:p>"
    ));
    assert_eq!(out_body(&part), "<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p>");
    assert_eq!(codes(&part), ["W103"]);
    let message = &part.diagnostics[0].message;
    assert!(
        message.contains("{{name}}") && message.contains("<w:b/>"),
        "{message}"
    );
}

#[test]
fn survey_formatting_patterns_all_warn() {
    let cases = [
        ("", "<w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr>"),
        ("", "<w:rPr><w:i/><w:color w:val=\"FF0000\"/></w:rPr>"),
        (
            "<w:rPr><w:i/></w:rPr>",
            "<w:rPr><w:rFonts w:ascii=\"Arial\"/><w:sz w:val=\"20\"/></w:rPr>",
        ),
        ("", "<w:rPr><w:rFonts w:ascii=\"Arial\"/></w:rPr>"),
    ];
    for (first, second) in cases {
        let (_, part) = norm(&format!(
            "<w:p><w:r>{first}<w:t>{{{{</w:t></w:r><w:r>{second}<w:t>x}}}}</w:t></w:r></w:p>"
        ));
        assert_eq!(codes(&part), ["W103"], "{first} / {second}");
        assert!(out_body(&part).starts_with(&format!("<w:p><w:r>{first}<w:t>{{{{x}}}}")));
    }
}

#[test]
fn language_and_proofing_differences_do_not_warn() {
    let (_, part) = norm(
        r#"<w:p><w:r><w:rPr><w:b/><w:lang w:val="en-US"/></w:rPr><w:t>{{</w:t></w:r><w:r><w:rPr><w:noProof/><w:b w:val="1"/></w:rPr><w:t>x}}</w:t></w:r></w:p>"#,
    );
    assert!(part.diagnostics.is_empty(), "{:?}", part.diagnostics);
}

// ---------- errors ----------

#[test]
fn unclosed_tag_is_e001_and_xml_unchanged() {
    let (input, part) =
        norm("<w:p><w:r><w:t>Dear {{name</w:t></w:r><w:r><w:t>, hi</w:t></w:r></w:p>");
    assert_eq!(part.xml, input.as_bytes());
    assert_eq!(codes(&part), ["E001"]);
    assert!(part.diagnostics[0].location.snippet.contains("{{name, hi"));
}

#[test]
fn tag_spanning_tab_or_break_is_e009() {
    for barrier in ["<w:tab/>", "<w:br/>", "<w:drawing/>"] {
        let (input, part) = norm(&format!(
            "<w:p><w:r><w:t>{{{{a</w:t>{barrier}<w:t>b}}}}</w:t></w:r></w:p>"
        ));
        assert_eq!(part.xml, input.as_bytes(), "{barrier}");
        assert_eq!(codes(&part), ["E009"], "{barrier}");
    }
}

#[test]
fn deleted_text_and_field_codes_are_not_searched() {
    let (input, part) = norm(
        r#"<w:p><w:del><w:r><w:delText>{{gone}}</w:delText></w:r></w:del><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>{{code}}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    assert_eq!(part.xml, input.as_bytes());
    assert!(part.spans.is_empty() && part.diagnostics.is_empty());
}

#[test]
fn tag_inside_field_result_is_found_but_crossing_a_field_is_e009() {
    let field = |result: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let (_, inside) = norm(&field("<w:r><w:t>{{a</w:t></w:r><w:r><w:t>}}</w:t></w:r>"));
    assert_eq!(inside.spans[0].text, "{{a}}");
    assert!(inside.diagnostics.is_empty());

    let (_, crossing) = norm(&format!(
        "<w:p><w:r><w:t>{{{{a</w:t></w:r></w:p>{}",
        field("<w:r><w:t>}}</w:t></w:r>")
    ));
    assert_eq!(codes(&crossing), ["E001"]); // different paragraphs: never merged
    let (_, crossing) = norm(
        r#"<w:p><w:r><w:t>{{a</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:t>}}</w:t></w:r></w:p>"#,
    );
    assert_eq!(codes(&crossing), ["E009"]);
}

#[test]
fn error_location_reports_table_row_and_cell() {
    let (_, part) = norm(
        "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc><w:tc><w:p><w:r><w:t>{{x</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
    );
    let location = &part.diagnostics[0].location;
    assert_eq!(location.paragraph, 3);
    let cell = location.table.unwrap();
    assert_eq!((cell.table, cell.row, cell.cell), (1, 2, 2));
    assert!(
        part.diagnostics[0]
            .to_string()
            .contains("table 1, row 2, cell 2")
    );
}

#[test]
fn malformed_xml_is_an_error() {
    let err = normalize_part(
        "word/document.xml",
        b"<w:document><w:p></w:document>",
        &Delimiters::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "E008");
}
