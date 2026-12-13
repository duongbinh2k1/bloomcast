//! Parsing all tags of a part: E001/E004 per tag, E002/E003 block structure.

use bloomcast_core::normalize::{Delimiters, normalize_part};
use bloomcast_core::syntax::{BUILTIN_FORMATTERS, ParsedPart, Tag, parse_part};

fn parse(paragraphs: &[&str]) -> ParsedPart {
    let body: String = paragraphs
        .iter()
        .map(|p| format!("<w:p><w:r><w:t xml:space=\"preserve\">{p}</w:t></w:r></w:p>"))
        .collect();
    let xml = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    let part = normalize_part("word/document.xml", xml.as_bytes(), &Delimiters::default()).unwrap();
    parse_part(&part, &Delimiters::default(), BUILTIN_FORMATTERS)
}

fn codes(parsed: &ParsedPart) -> Vec<&str> {
    parsed.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn well_formed_blocks_have_no_diagnostics() {
    let parsed = parse(&[
        "{{#each items}}",
        "{{@number}}. {{name | upper}} {{#if price > 0}}{{price | money}}{{else if free}}free{{else}}—{{/if}}",
        "{{else}}No items{{/each}}",
        "{{#unless paid}}Unpaid{{/unless}} \\{{literal}}",
    ]);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    assert_eq!(parsed.tags.len(), 12);
    assert!(matches!(parsed.tags[0].tag, Tag::Each { .. }));
    assert_eq!(parsed.tags[0].text, "{{#each items}}");
    assert_eq!(parsed.tags[0].location.paragraph, 1);
}

#[test]
fn syntax_error_is_e001_with_location() {
    let parsed = parse(&["ok {{name}}", "bad {{a |}}"]);
    assert_eq!(codes(&parsed), ["E001"]);
    let d = &parsed.diagnostics[0];
    assert_eq!(d.location.paragraph, 2);
    assert!(
        d.message.contains("{{a |}}") && d.message.contains("expected a formatter name"),
        "{}",
        d.message
    );
    assert_eq!(parsed.tags.len(), 1, "invalid tags are not returned");
}

#[test]
fn unknown_formatter_is_e004() {
    let parsed = parse(&["{{total | moneyy}} {{x | upper | nope:1}}"]);
    assert_eq!(codes(&parsed), ["E004", "E004"]);
    assert!(
        parsed.diagnostics[0].message.contains("\"moneyy\""),
        "{}",
        parsed.diagnostics[0].message
    );
}

#[test]
fn unclosed_block_is_e002_at_the_opening_tag() {
    let parsed = parse(&["{{#each items}}", "{{name}}"]);
    assert_eq!(codes(&parsed), ["E002"]);
    assert_eq!(parsed.diagnostics[0].location.paragraph, 1);
    assert!(parsed.diagnostics[0].message.contains("{{#each items}}"));
}

#[test]
fn mismatched_close_is_e003() {
    let parsed = parse(&["{{#if x}}", "{{/each}}"]);
    assert_eq!(codes(&parsed), ["E003", "E002"]);
    assert!(
        parsed.diagnostics[0].message.contains("{{/each}}")
            && parsed.diagnostics[0].message.contains("{{#if x}}")
    );
}

#[test]
fn close_without_open_is_e003() {
    let parsed = parse(&["text {{/if}}"]);
    assert_eq!(codes(&parsed), ["E003"]);
}

#[test]
fn misplaced_else_is_e001() {
    assert_eq!(codes(&parse(&["{{else}}"])), ["E001"]);
    assert_eq!(
        codes(&parse(&["{{#each a}}{{else if b}}{{/each}}"])),
        ["E001"]
    );
    assert_eq!(
        codes(&parse(&["{{#if a}}{{else}}{{else}}{{/if}}"])),
        ["E001"]
    );
    assert_eq!(
        codes(&parse(&["{{#if a}}{{else}}{{else if b}}{{/if}}"])),
        ["E001"]
    );
}

#[test]
fn nesting_deeper_than_the_limit_is_e007() {
    let open = "{{#if a}}".repeat(33);
    let close = "{{/if}}".repeat(33);
    let parsed = parse(&[&format!("{open}{close}")]);
    assert_eq!(codes(&parsed), ["E007"]);
}

#[test]
fn comments_produce_no_output_tags_but_are_kept() {
    let parsed = parse(&["{{! internal note }}text"]);
    assert!(parsed.diagnostics.is_empty());
    assert!(matches!(parsed.tags[0].tag, Tag::Comment));
}
