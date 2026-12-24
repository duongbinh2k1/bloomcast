//! Typst backend: headers and footers taller than their margin.

mod common;

use bloomcast_typst::{Error, Options, convert};
use common::{docx_with_stories, fonts};

/// A page 480pt wide between margins of 60pt, 50pt above and below, its
/// header and footer 25pt from the page's edges.
const PAGE: &str = r#"<w:pgSz w:w="12000" w:h="16000"/><w:pgMar w:top="1000" w:right="1200" w:bottom="1000" w:left="1200" w:header="500" w:footer="500" w:gutter="0"/>"#;
const LINE: &str = "<w:p><w:r><w:t>Line</w:t></w:r></w:p>";

fn body(properties: &str) -> String {
    format!("{LINE}<w:sectPr>{PAGE}{properties}</w:sectPr>")
}

/// A one-cell table 100pt wide with a text of `words` words.
fn table(properties: &str, words: usize) -> String {
    let text = "organization ".repeat(words);
    format!(
        r#"<w:tbl><w:tblPr>{properties}</w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#
    )
}

fn source(case: &str, properties: &str, stories: &[(&str, &str, &str)]) -> String {
    let docx = docx_with_stories(case, &body(properties), stories);
    convert(&docx, &fonts(), Options::default()).unwrap().source
}

/// The page margin of `side` the document sets.
fn margin(source: &str, side: &str) -> f64 {
    let margins = source.split("margin: (").nth(1).unwrap();
    let value = margins.split(&format!("{side}: ")).nth(1).unwrap();
    value.split("pt").next().unwrap().parse().unwrap()
}

#[test]
fn text_wrapped_in_a_header_table_pushes_the_body_down() {
    let one = source("invoice-basic", "", &[("header", "default", LINE)]);
    assert_eq!(margin(&one, "top"), 50.0, "{one}");
    // Twelve words of which one fits on a line: 12 lines, not one.
    let tall = table("", 12);
    let tall = source("invoice-basic", "", &[("header", "default", &tall)]);
    assert!(margin(&tall, "top") > 25.0 + 12.0 * 10.0, "{tall}");
    let footer = table("", 12);
    let footer = source("invoice-basic", "", &[("footer", "default", &footer)]);
    assert!(margin(&footer, "bottom") > 25.0 + 12.0 * 10.0, "{footer}");
}

#[test]
fn a_logo_in_the_header_pushes_the_body_down() {
    // 100pt tall.
    let logo = r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="1270000"/><a:graphic><a:graphicData><a:blip r:embed="rIdMedia1"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let source = source("images", "", &[("header", "default", logo)]);
    let top = margin(&source, "top");
    assert!((125.0..150.0).contains(&top), "{top}: {source}");
}

#[test]
fn a_tall_first_page_header_moves_the_first_page_only() {
    let tall = table("", 12);
    let stories = [
        ("header", "first", tall.as_str()),
        ("header", "default", LINE),
        ("footer", "first", tall.as_str()),
        ("footer", "default", LINE),
    ];
    let first = source("invoice-basic", "<w:titlePg/>", &stories);
    assert_eq!(margin(&first, "top"), 50.0, "{first}");
    assert_eq!(margin(&first, "bottom"), 50.0, "{first}");
    assert!(first.contains("#v("), "{first}");
    assert!(
        first.contains("#place(bottom, float: true, clearance: 0pt, block(height: "),
        "{first}"
    );
    // Without `w:titlePg` the first-page stories are not shown.
    let unused = source("invoice-basic", "", &stories);
    assert_eq!(margin(&unused, "top"), 50.0, "{unused}");
    assert!(!unused.contains("float: true"), "{unused}");
}

#[test]
fn a_negative_margin_stays_under_a_taller_header() {
    let tall = table("", 12);
    let exact = body("").replace(r#"w:top="1000""#, r#"w:top="-1000""#);
    let docx = docx_with_stories("invoice-basic", &exact, &[("header", "default", &tall)]);
    let source = convert(&docx, &fonts(), Options::default()).unwrap().source;
    assert_eq!(margin(&source, "top"), 50.0, "{source}");
}

#[test]
fn a_header_taller_than_the_page_still_leaves_room_for_text() {
    let huge = table("", 200);
    let docx = docx_with_stories("invoice-basic", &body(""), &[("header", "default", &huge)]);
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    assert_eq!(rendered.pages, 1);
    assert!(margin(&rendered.source, "top") < 800.0);
}

#[test]
fn a_floating_header_table_of_many_lines_is_kept_out_of_the_body() {
    let floating = |words| {
        let place =
            r#"<w:tblpPr w:vertAnchor="page" w:horzAnchor="page" w:tblpX="1200" w:tblpY="300"/>"#;
        let header = table(place, words);
        let docx = docx_with_stories(
            "invoice-basic",
            &body(""),
            &[("header", "default", &header)],
        );
        convert(&docx, &fonts(), Options::default()).map(|r| r.pages)
    };
    assert_eq!(floating(1).unwrap(), 1);
    // One paragraph, but far taller than one line.
    assert!(matches!(
        floating(12),
        Err(Error::Unsupported(f)) if f.contains(&"floating-tables")
    ));
}
