//! Typst backend: tables, pictures, frames and metafiles.

mod common;

use bloomcast_typst::model::Block;
use bloomcast_typst::{Error, Mode, Options, convert, read_model, typst_source};
use common::{BEST_EFFORT, docx_from, docx_with_body, docx_with_media, fonts};

#[test]
fn cell_borders_override_the_table_per_side() {
    let body = r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single"/><w:left w:val="single"/><w:bottom w:val="single"/><w:right w:val="single"/><w:insideH w:val="single"/><w:insideV w:val="single"/></w:tblBorders><w:tblInd w:w="-720" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcBorders><w:top w:val="nil"/><w:left w:val="nil"/><w:bottom w:val="nil"/><w:right w:val="nil"/></w:tcBorders></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    assert!(source.contains("#pad(left: -36pt)"), "{source}");
    assert!(
        source.contains("stroke: (top: none, left: none, bottom: none, right: none)"),
        "{source}"
    );
    assert!(
        source.contains("stroke: (top: 0.5pt + black, left: 0.5pt + black, bottom: 0.5pt + black, right: 0.5pt + black)"),
        "{source}"
    );
}

#[test]
fn rows_that_cannot_split_stay_whole_and_borders_take_room() {
    let docx = docx_with_body(
        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:cantSplit/></w:trPr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    );
    let source = typst_source(&docx, &fonts()).unwrap();
    assert_eq!(
        source.matches("top, breakable: false").count(),
        1,
        "{source}"
    );
    // Each row's top border, and the table's bottom one, add to the inset.
    assert_eq!(source.matches("inset: (top: 0.5pt").count(), 2, "{source}");
    assert!(source.contains("bottom: 0.5pt, right"), "{source}");
}

#[test]
fn text_wraps_beside_a_floating_picture() {
    let picture = |wrap: &str, horizontal: &str| {
        format!(
            r#"<w:r><w:drawing><wp:anchor distB="76200" distL="114300" distR="114300"><wp:positionH relativeFrom="column">{horizontal}</wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1270000" cy="1016000"/>{wrap}<a:graphic><a:graphicData><a:blip r:embed="rIdMedia1"/></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
        )
    };
    let text = "Words beside the picture go on below it. ".repeat(12);
    let body = format!(
        r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr>{}<w:r><w:t>{text}</w:t></w:r></w:p>
<w:p><w:r><w:t>Second paragraph.</w:t></w:r></w:p>
<w:p>{}<w:r><w:t>Below a picture.</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p>{}<w:r><w:t>In a cell.</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        picture(
            r#"<wp:wrapSquare wrapText="bothSides"/>"#,
            "<wp:align>right</wp:align>"
        ),
        picture("<wp:wrapTopAndBottom/>", "<wp:align>center</wp:align>"),
        picture(
            r#"<wp:wrapSquare wrapText="bothSides"/>"#,
            "<wp:posOffset>0</wp:posOffset>"
        ),
    );
    let docx = docx_from("images", &body);
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);

    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    let source = &rendered.source;
    // 100pt picture at the right edge with a 9pt gap on its left.
    assert_eq!(
        source.matches("#bloomcast-wrap(\"right\", 109pt,").count(),
        1,
        "{source}"
    );
    // The second paragraph may run beside it too; the third has a picture
    // of its own, placed in a block above its text.
    assert!(source.contains("Second paragraph."), "{source}");
    assert!(source.contains("#linebreak(justify: true)"), "{source}");
    assert!(
        source
            .contains("#block(width: 100%, height: 86pt)[#place(top + left, dx: 157.65pt, dy: 0pt"),
        "{source}"
    );
    // In a cell the picture is drawn over the text, so strict mode refuses.
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );
    assert!(rendered.unsupported.contains("text-wrap"));
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    assert!(matches!(
        convert(&docx, &fonts(), strict),
        Err(Error::Unsupported(_))
    ));
    assert_eq!(rendered.pages, 1);
}

#[test]
fn frames_are_grouped_and_placed() {
    let frame = |attrs: &str, text: &str| {
        format!(r#"<w:p><w:pPr><w:framePr {attrs}/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
    };
    let side =
        r#"w:w="2400" w:wrap="around" w:vAnchor="text" w:hAnchor="margin" w:x="0" w:hSpace="180""#;
    let body = [
        r#"<w:p><w:pPr><w:framePr w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/></w:pPr><w:r><w:rPr><w:sz w:val="72"/></w:rPr><w:t>D</w:t></w:r></w:p>"#.to_string(),
        "<w:p><w:r><w:t>rop cap text.</w:t></w:r></w:p>".to_string(),
        frame(side, "Frame one."),
        frame(side, "Frame two."),
        "<w:p><w:r><w:t>Beside.</w:t></w:r></w:p>".to_string(),
        frame(r#"w:w="2000" w:wrap="none" w:vAnchor="page" w:hAnchor="page" w:x="8000" w:y="400""#, "Over."),
        frame(r#"w:wrap="auto""#, "Plain."),
        frame(r#"w:w="2000" w:wrap="around" w:vAnchor="page" w:y="400""#, "Page frame."),
    ]
    .concat();
    let docx = docx_with_body(&body);
    let model = read_model(&docx).unwrap();
    let frames: Vec<usize> = model.sections[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Frame(f) => Some(f.blocks.len()),
            _ => None,
        })
        .collect();
    // Drop cap, two paragraphs in one frame, the overlay, the page frame;
    // the frame that states only its wrapping is a plain paragraph.
    assert_eq!(frames, [1, 2, 1, 1]);

    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    let source = &rendered.source;
    // The drop cap and the side frame each start a wrap.
    assert_eq!(source.matches("#bloomcast-wrap(").count(), 2, "{source}");
    assert!(
        source.contains("#bloomcast-wrap(\"left\", auto,"),
        "{source}"
    );
    assert!(
        source.contains("#bloomcast-wrap(\"left\", 129pt,"),
        "{source}"
    );
    assert!(
        source.contains("height: 0pt, sticky: true)[#context place("),
        "{source}"
    );
    // A frame placed from the page that text should run beside is not
    // laid out: strict mode refuses the document.
    assert!(rendered.unsupported.contains("frames"));
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    assert!(matches!(
        convert(&docx, &fonts(), strict),
        Err(Error::Unsupported(_))
    ));
}

/// A tiny EMF: a red rectangle.
fn tiny_emf() -> Vec<u8> {
    let mut out = Vec::new();
    let record = |out: &mut Vec<u8>, kind: u32, body: &[u32]| {
        out.extend(kind.to_le_bytes());
        out.extend((8 + 4 * body.len() as u32).to_le_bytes());
        for value in body {
            out.extend(value.to_le_bytes());
        }
    };
    // Header: bounds, frame (0.01 mm), " EMF", version, size, records,
    // handles, reserved, description, palette, device px, device mm.
    let header = [
        0,
        0,
        99,
        49,
        0,
        0,
        2646,
        1323,
        0x464D_4520,
        0x10000,
        0,
        5,
        2,
        0,
        0,
        0,
        0,
        1000,
        500,
        265,
        132,
    ];
    record(&mut out, 1, &header);
    record(&mut out, 39, &[1, 0, 0x0000_00FF, 0]);
    record(&mut out, 37, &[1]);
    record(&mut out, 43, &[10, 10, 90, 40]);
    record(&mut out, 14, &[0, 16, 20]);
    let size = out.len() as u32;
    out[48..52].copy_from_slice(&size.to_le_bytes());
    out
}

/// A tiny WMF: a blue rectangle.
fn tiny_wmf() -> Vec<u8> {
    let records: [&[u16]; 6] = [
        &[0x020B, 0, 0],
        &[0x020C, 50, 100],
        &[0x02FC, 0, 0, 0x00FF, 0],
        &[0x012D, 0],
        &[0x041B, 40, 90, 10, 10],
        &[0x0000],
    ];
    let mut words: Vec<u16> = Vec::new();
    for record in records {
        let size = record.len() as u32 + 2;
        words.extend([size as u16, (size >> 16) as u16]);
        words.extend(record);
    }
    let total = words.len() as u32 + 9;
    let mut out: Vec<u16> = vec![1, 9, 0x0300, total as u16, (total >> 16) as u16, 1, 7, 0, 0];
    out.extend(words);
    out.into_iter().flat_map(u16::to_le_bytes).collect()
}

const VML: &str =
    r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;

#[test]
fn metafile_pictures_are_drawn_as_svg() {
    let body = format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><a:graphic><a:graphicData><a:blip r:embed="rIdE"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r><w:r><w:pict {VML}><v:shapetype id="t75"/><v:shape style="width:100pt;height:50pt"><v:imagedata r:id="rIdW" o:title=""/></v:shape></w:pict></w:r><w:r><w:object {VML}><v:shape style="width:2in;height:1in" o:ole=""><v:imagedata r:id="rIdW"/></v:shape></w:object></w:r></w:p>"#
    );
    let docx = docx_with_media(
        &body,
        &[("rIdE", "a.emf", tiny_emf()), ("rIdW", "b.wmf", tiny_wmf())],
    );
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    // One SVG per part, shared by the two pictures of the WMF.
    assert_eq!(model.files.len(), 2, "{:?}", model.files.keys());
    for (path, svg) in &model.files {
        assert!(path.ends_with(".svg"), "{path}");
        let svg = String::from_utf8_lossy(svg);
        // The rectangle is drawn in its colour (red EMF, blue WMF).
        assert!(svg.contains("#ff0000") || svg.contains("#0000ff"), "{svg}");
    }
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains("width: 144pt, height: 72pt"), "{source}");
    convert(&docx, &fonts(), Options::default()).unwrap();
}

#[test]
fn unreadable_metafiles_are_outside_the_subset_and_floating_vml_is_placed() {
    let mut broken = tiny_emf();
    broken.truncate(60);
    let body = format!(
        r#"<w:p><w:r><w:pict {VML}><v:shape style="width:10pt;height:10pt"><v:imagedata r:id="rIdE"/></v:shape></w:pict></w:r></w:p>"#
    );
    let docx = docx_with_media(&body, &[("rIdE", "a.emf", broken)]);
    let error = convert(&docx, &fonts(), Options::default()).unwrap_err();
    assert!(
        matches!(&error, Error::Unsupported(f) if f.contains(&"images")),
        "{error:?}"
    );

    let body = format!(
        r#"<w:p><w:r><w:pict {VML}><v:shape style="position:absolute;width:10pt;height:10pt"><v:imagedata r:id="rIdE"/></v:shape></w:pict></w:r></w:p>"#
    );
    let docx = docx_with_media(&body, &[("rIdE", "a.emf", tiny_emf())]);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(
        source.contains("#place(top + left, dx: 0pt, dy: 0pt, image("),
        "{source}"
    );
    convert(&docx, &fonts(), Options::default()).unwrap();
}

/// A one-cell table of `width` twips, aligned by `jc`, on a page 480pt wide
/// between its margins.
fn aligned_table(jc: &str, width: u32) -> Vec<u8> {
    docx_with_body(&format!(
        r#"<w:tbl><w:tblPr><w:jc w:val="{jc}"/><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="{width}"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/><w:sectPr><w:pgSz w:w="12000" w:h="16000"/><w:pgMar w:top="1000" w:right="1200" w:bottom="1000" w:left="1200" w:header="500" w:footer="500" w:gutter="0"/></w:sectPr>"#
    ))
}

#[test]
fn tables_wider_than_the_column_keep_their_alignment() {
    // Word aligns a table wider than its column by its right edge or its
    // centre, running past the left margin; Typst's `align` would not.
    let cases = [
        ("right", 12000, "#pad(left: -120pt)[#align(left)[#table("),
        ("center", 12000, "#pad(left: -60pt)[#align(left)[#table("),
        ("right", 6000, "#pad(left: 180pt)[#align(left)[#table("),
        ("left", 12000, "#pad(left: 0pt)[#align(left)[#table("),
    ];
    for (jc, width, expected) in cases {
        let source = typst_source(&aligned_table(jc, width), &fonts()).unwrap();
        assert!(source.contains(expected), "{jc} {width}: {source}");
    }
}

#[test]
fn rows_keep_their_minimum_height() {
    // Typst rows have no minimum: an empty column as tall as `w:trHeight`
    // (less the cell margins) holds the row open.
    let body = r#"<w:tbl><w:tblPr><w:tblCellMar><w:top w:w="40" w:type="dxa"/><w:bottom w:w="60" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:trPr><w:trHeight w:val="1000" w:hRule="atLeast"/></w:trPr><w:tc><w:p><w:r><w:t>Tall</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vAlign w:val="center"/><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Spans</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>Plain</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    let struts: Vec<&str> = source
        .lines()
        .filter(|l| l.starts_with("#grid(columns: (0pt, 1fr)"))
        .collect();
    // 50pt less 2pt and 3pt of margins, in the one-row cell only.
    assert_eq!(
        struts,
        ["#grid(columns: (0pt, 1fr), align: left + top, box(height: 45pt), ["],
        "{source}"
    );
    let rendered = convert(&docx_with_body(body), &fonts(), BEST_EFFORT).unwrap();
    assert!(rendered.pdf.starts_with(b"%PDF"));
}

#[test]
fn text_runs_on_the_side_a_picture_leaves_free() {
    // A 100pt picture 150pt into a column of 415pt: room on both sides.
    let source = |wrap_text: &str, width: u32| {
        let body = format!(
            r#"<w:p><w:r><w:drawing><wp:anchor distL="0" distR="0"><wp:positionH relativeFrom="column"><wp:posOffset>1905000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="{width}" cy="635000"/><wp:wrapSquare wrapText="{wrap_text}"/><a:graphic><a:graphicData><a:blip r:embed="rIdMedia1"/></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r><w:r><w:t>Words by the picture.</w:t></w:r></w:p>"#
        );
        convert(&docx_from("images", &body), &fonts(), Options::default()).map(|r| r.source)
    };
    let both = source("bothSides", 1_270_000);
    assert!(
        matches!(&both, Err(Error::Unsupported(f)) if f.contains(&"text-wrap")),
        "{both:?}"
    );
    let right = source("right", 1_270_000).unwrap();
    assert!(
        right.contains(r#"#bloomcast-wrap("left", 250pt,"#),
        "{right}"
    );
    let left = source("left", 1_270_000).unwrap();
    assert!(left.contains(r#"#bloomcast-wrap("right","#), "{left}");
    let largest = source("largest", 1_270_000).unwrap();
    assert!(largest.contains(r#"#bloomcast-wrap("left","#), "{largest}");
    // Less than an inch on the right: text goes on below, as beside a table.
    let below = source("right", 2_540_000).unwrap();
    assert!(!below.contains("#bloomcast-wrap("), "{below}");
}
