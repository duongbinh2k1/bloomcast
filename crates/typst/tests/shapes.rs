//! Typst backend: Word shapes, groups and text boxes, legacy VML drawings,
//! and tables whose rows do not fill the grid.

mod common;

use bloomcast_typst::{Mode, Options, convert, typst_source};
use common::{docx_with_body, fonts};

const STRICT: Options = Options {
    mode: Mode::Strict,
    pdf_a: false,
    created: None,
    threads: 0,
};

/// A run holding a Word shape or group (`graphic`, of kind `uri`) of
/// 200 × 100 pt, anchored to the paragraph or in the line.
fn drawing(uri: &str, graphic: &str, anchored: bool) -> String {
    let frame = if anchored {
        r#"<wp:anchor><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="2540000" cy="1270000"/><wp:wrapNone/>"#
    } else {
        r#"<wp:inline><wp:extent cx="2540000" cy="1270000"/>"#
    };
    let end = if anchored {
        "</wp:anchor>"
    } else {
        "</wp:inline>"
    };
    format!(
        r#"<w:r><w:drawing>{frame}<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/{uri}">{graphic}</a:graphicData></a:graphic>{end}</w:drawing></w:r>"#
    )
}

/// A `wps:wsp` of preset `geometry` at `x`, 100 × 100 pt, holding `text`.
fn shape(geometry: &str, x: i64, text: &str) -> String {
    format!(
        r#"<wps:wsp xmlns:wps="s"><wps:spPr><a:xfrm><a:off x="{x}" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr anchor="ctr"/></wps:wsp>"#
    )
}

#[test]
fn text_boxes_are_written_inside_their_shape() {
    let body = format!(
        "<w:p>{}<w:r><w:t>Body text.</w:t></w:r></w:p>",
        drawing(
            "wordprocessingShape",
            &shape("ellipse", 0, "In the oval"),
            true
        )
    );
    let docx = docx_with_body(&body);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(
        source.contains("ellipse(width: 200pt, height: 100pt"),
        "{source}"
    );
    assert!(source.contains("In the oval"), "{source}");
    // The text goes in the oval's text rectangle, centred in it.
    assert!(source.contains("#align(horizon)"), "{source}");
    assert!(source.contains("dx: 29.29pt, dy: 14.64pt"), "{source}");
    convert(&docx, &fonts(), STRICT).unwrap();
}

#[test]
fn groups_draw_each_shape_with_its_own_text() {
    let group = format!(
        r#"<wpg:wgp xmlns:wpg="g"><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="2540000" cy="1270000"/></a:xfrm></wpg:grpSpPr>{}{}</wpg:wgp>"#,
        shape("rect", 0, "First box"),
        shape("roundRect", 1_270_000, "Second box")
    );
    let docx = docx_with_body(&format!(
        "<w:p>{}</w:p>",
        drawing("wordprocessingGroup", &group, false)
    ));
    let source = typst_source(&docx, &fonts()).unwrap();
    let first = source.find("First box").unwrap();
    let second = source.find("Second box").unwrap();
    assert!(first < second, "{source}");
    convert(&docx, &fonts(), STRICT).unwrap();
}

#[test]
fn a_shape_is_drawn_from_itself_rather_than_its_fallback() {
    let body = format!(
        r#"<w:p><w:r><mc:AlternateContent xmlns:mc="m"><mc:Choice Requires="wps">{}</mc:Choice><mc:Fallback><w:pict><v:shape xmlns:v="v" style="width:1pt;height:1pt" path="m0,0l1,1e"/></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#,
        drawing("wordprocessingShape", &shape("rect", 0, "Chosen"), false)
            .trim_start_matches("<w:r>")
            .trim_end_matches("</w:r>")
    );
    let docx = docx_with_body(&body);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains("Chosen"), "{source}");
    convert(&docx, &fonts(), STRICT).unwrap();
}

#[test]
fn legacy_rules_lines_and_text_boxes_are_drawn() {
    let body = r##"<w:p><w:r><w:pict><v:rect xmlns:v="v" xmlns:o="o" style="width:0;height:2.25pt" o:hralign="center" o:hrstd="t" o:hr="t" fillcolor="gray" stroked="f"/></w:pict></w:r></w:p>
<w:p><w:r><w:pict><v:line xmlns:v="v" style="position:absolute" from="0,12pt" to="200pt,12pt" strokecolor="#c00000" strokeweight="1pt"/></w:pict></w:r></w:p>
<w:p><w:r><w:pict><v:shapetype xmlns:v="v" id="_x0000_t202" path="m,l,21600r21600,l21600,xe"/><v:shape xmlns:v="v" type="#_x0000_t202" style="width:150pt;height:40pt" fillcolor="#ffffcc"><v:textbox><w:txbxContent><w:p><w:r><w:t>Legacy box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>
<w:p><w:r><w:pict/></w:r></w:p>"##;
    let docx = docx_with_body(body);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(
        source.contains(r##"#box(width: 100%)[#align(center, box(width: 100%, height: 2.25pt, fill: rgb("#808080")))]"##),
        "{source}"
    );
    assert!(
        source
            .contains("line(start: (0pt, 0pt), end: (200pt, 0pt), stroke: 1pt + rgb(\"#c00000\")"),
        "{source}"
    );
    assert!(source.contains("Legacy box"), "{source}");
    assert!(source.contains("fill: rgb(\"#ffffcc\")"), "{source}");
    convert(&docx, &fonts(), STRICT).unwrap();
}

#[test]
fn rows_short_of_the_grid_and_offset_merges_keep_their_columns() {
    // The second row skips a grid column and ends early; the third
    // continues a merge whose width differs from the cell above it.
    let body = r#"<w:tbl><w:tblGrid><w:gridCol w:w="1500"/><w:gridCol w:w="1500"/><w:gridCol w:w="1500"/></w:tblGrid>
<w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>d</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>e</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let docx = docx_with_body(body);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(
        source.contains("table.cell(x: 1, y: 0, colspan: 2, rowspan: 1"),
        "{source}"
    );
    assert!(
        source.contains("table.cell(x: 1, y: 1, colspan: 1"),
        "{source}"
    );
    assert!(
        source.contains("table.cell(x: 1, y: 2, colspan: 1"),
        "{source}"
    );
    convert(&docx, &fonts(), STRICT).unwrap();
}
