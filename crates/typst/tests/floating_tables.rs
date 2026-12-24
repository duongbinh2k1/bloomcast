//! Typst backend: floating tables (`w:tblpPr`).

mod common;

use bloomcast_typst::model::{Block, Placement, PositionFrom};
use bloomcast_typst::{Error, Options, convert, read_model, typst_source};
use common::{docx_with_body, docx_with_header, fonts};

/// A page 480pt wide and 700pt tall between margins of 60pt and 50pt.
const SECTION: &str = r#"<w:sectPr><w:pgSz w:w="12000" w:h="16000"/><w:pgMar w:top="1000" w:right="1200" w:bottom="1000" w:left="1200" w:header="500" w:footer="500" w:gutter="0"/></w:sectPr>"#;
const TEXT: &str = "<w:p><w:r><w:t>Text by the table.</w:t></w:r></w:p>";

/// A one-cell table of `width` twips with these `w:tblpPr` attributes.
fn table(attrs: &str, width: u32) -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblpPr {attrs}/><w:tblInd w:w="400" w:type="dxa"/><w:jc w:val="right"/></w:tblPr><w:tblGrid><w:gridCol w:w="{width}"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    )
}

fn source(body: &str) -> String {
    let docx = docx_with_body(&format!("{body}{SECTION}"));
    // Strict mode: the document is inside the subset.
    convert(&docx, &fonts(), Options::default()).unwrap();
    typst_source(&docx, &fonts()).unwrap()
}

fn refused(body: &str) -> bool {
    let docx = docx_with_body(&format!("{body}{SECTION}"));
    matches!(
        convert(&docx, &fonts(), Options::default()),
        Err(Error::Unsupported(f)) if f.contains(&"floating-tables")
    )
}

#[test]
fn a_floating_table_is_a_frame_with_its_own_place() {
    let attrs = r#"w:leftFromText="180" w:rightFromText="200" w:topFromText="20" w:bottomFromText="40" w:vertAnchor="text" w:horzAnchor="page" w:tblpX="2000" w:tblpY="100""#;
    let body = format!(
        "{}{}{TEXT}{SECTION}",
        table(attrs, 3000),
        // Only distances: Word leaves such a table in the text.
        table(r#"w:leftFromText="180""#, 3000)
    );
    let model = read_model(&docx_with_body(&body)).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    let blocks = &model.sections[0].blocks;
    let Block::Frame(frame) = &blocks[0] else {
        panic!("{:?}", blocks[0]);
    };
    assert_eq!(frame.horizontal.from, PositionFrom::Page);
    assert_eq!(frame.horizontal.place, Placement::Offset(100.0));
    assert_eq!(frame.vertical.from, PositionFrom::Text);
    assert_eq!(frame.vertical.place, Placement::Offset(5.0));
    assert_eq!(frame.width, Some(150.0));
    let gaps = frame.gaps;
    assert_eq!(
        (gaps.left, gaps.right, gaps.top, gaps.bottom),
        (9.0, 10.0, 1.0, 2.0)
    );
    // Its place replaces the table's own indent and alignment.
    let [Block::Table(inner)] = &frame.blocks[..] else {
        panic!("{:?}", frame.blocks);
    };
    assert_eq!(inner.indent, 0.0);
    assert!(matches!(&blocks[1], Block::Table(t) if t.indent == 20.0));
}

#[test]
fn text_runs_beside_a_table_at_the_side_of_the_column() {
    let left = r#"w:rightFromText="180" w:vertAnchor="text" w:horzAnchor="margin" w:tblpX="-100" w:tblpY="1""#;
    let left = source(&format!("{}{TEXT}", table(left, 3000)));
    // From 5pt left of the column to 145pt, and 9pt clear of the text.
    assert!(
        left.contains(r#"#bloomcast-wrap("left", 154pt, pad(left: -5pt,"#),
        "{left}"
    );
    let right = r#"w:leftFromText="180" w:vertAnchor="text" w:horzAnchor="margin" w:tblpXSpec="right" w:tblpY="1""#;
    let right = source(&format!("{}{TEXT}", table(right, 3000)));
    assert!(
        right.contains(r#"#bloomcast-wrap("right", 159pt, pad(left: 9pt,"#),
        "{right}"
    );
}

#[test]
fn text_goes_on_below_a_table_that_leaves_it_no_room() {
    // 440pt of 480pt: less than an inch is left on either side.
    let attrs = r#"w:vertAnchor="text" w:horzAnchor="margin" w:tblpXSpec="center" w:tblpY="1""#;
    let source = source(&format!("{TEXT}{}{TEXT}", table(attrs, 8800)));
    assert!(!source.contains("#bloomcast-wrap("), "{source}");
    assert!(source.contains("#pad(left: 20pt, top: 0.05pt,"), "{source}");
}

#[test]
fn a_wide_floating_table_breaks_across_pages() {
    let row = "<w:tr><w:tc><w:p><w:r><w:t>Row</w:t></w:r></w:p></w:tc></w:tr>".repeat(200);
    let attrs = r#"w:vertAnchor="text" w:horzAnchor="margin" w:tblpY="1""#;
    let body = table(attrs, 9600).replace("</w:tbl>", &format!("{row}</w:tbl>"));
    let docx = docx_with_body(&format!("{body}{TEXT}{SECTION}"));
    let rendered = convert(&docx, &fonts(), Options::default()).unwrap();
    assert!(rendered.pages > 2, "{} pages", rendered.pages);
}

#[test]
fn a_page_position_is_followed_where_the_page_starts() {
    // The text starts 50pt down the page.
    let at = |y: u32| {
        table(
            &format!(r#"w:vertAnchor="page" w:horzAnchor="margin" w:tblpX="0" w:tblpY="{y}""#),
            9600,
        )
    };
    let below = source(&format!("{}{TEXT}", at(1100)));
    assert!(below.contains("#pad(left: 0pt, top: 5pt,"), "{below}");
    // A letterhead reaching into the top margin.
    let above = source(&format!("{}{TEXT}", at(400)));
    assert!(above.contains("dy: -30pt"), "{above}");
    // Not squeezed into the space it leaves in the text.
    assert!(
        above.contains("block(height: measure(c).height, c)"),
        "{above}"
    );

    // Far down the page, or after text whose height is not known here.
    assert!(refused(&format!("{}{TEXT}", at(8000))));
    assert!(refused(&format!("{TEXT}{}{TEXT}", at(1100))));
}

#[test]
fn a_wide_table_stands_on_the_bottom_margin() {
    // As the abstract of Word's cover pages does.
    let attrs =
        r#"w:topFromText="180" w:horzAnchor="margin" w:tblpXSpec="center" w:tblpYSpec="bottom""#;
    let source = source(&format!("{TEXT}{}{TEXT}", table(attrs, 9600)));
    assert!(
        source.contains("#place(bottom + left, float: true, clearance: 9pt, dx: 0pt,"),
        "{source}"
    );
    // Text would run beside a narrow one.
    assert!(refused(&format!("{TEXT}{}{TEXT}", table(attrs, 3000))));
}

#[test]
fn places_this_layout_cannot_follow_are_refused() {
    let side = |spec: &str| {
        format!(r#"w:vertAnchor="text" w:horzAnchor="margin" w:tblpXSpec="{spec}" w:tblpY="1""#)
    };
    // Text on both sides.
    assert!(refused(&format!("{}{TEXT}", table(&side("center"), 3000))));
    // Two tables side by side.
    assert!(refused(&format!(
        "{}{}{TEXT}",
        table(&side("left"), 3000),
        table(&side("right"), 3000)
    )));
}

#[test]
fn a_header_table_is_placed_on_the_page() {
    let at = |y: &str| {
        let attrs = format!(r#"w:vertAnchor="page" w:horzAnchor="page" w:tblpXSpec="right" {y}"#);
        docx_with_header(
            &format!("{TEXT}{SECTION}"),
            &format!("{}<w:p/>", table(&attrs, 3000)),
        )
    };
    let docx = at(r#"w:tblpY="300""#);
    convert(&docx, &fonts(), Options::default()).unwrap();
    let source = typst_source(&docx, &fonts()).unwrap();
    // The page is 600pt wide, the table 150pt.
    assert!(
        source.contains(
            "place(top + left, dx: 450pt - here().position().x, dy: 15pt - here().position().y"
        ),
        "{source}"
    );
    // Standing on the page's bottom edge, whatever its height.
    let bottom = at(r#"w:tblpYSpec="bottom""#);
    convert(&bottom, &fonts(), Options::default()).unwrap();
    let source = typst_source(&bottom, &fonts()).unwrap();
    // One line above the page's foot at 800pt.
    let y: f64 = source
        .split("dy: ")
        .filter_map(|rest| rest.split_once("pt - here()")?.0.parse().ok())
        .next()
        .unwrap();
    assert!((780.0..795.0).contains(&y), "{y}: {source}");
    // Reaching into the text, which Word would wrap around it.
    assert!(matches!(
        convert(&at(r#"w:tblpY="3000""#), &fonts(), Options::default()),
        Err(Error::Unsupported(f)) if f.contains(&"floating-tables")
    ));
}
