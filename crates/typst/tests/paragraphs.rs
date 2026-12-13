//! Typst backend: paragraph layout (indents, tabs, borders, breaks).

mod common;

use bloomcast_typst::model::Block;
use bloomcast_typst::{Mode, Options, convert, read_model, typst_source};
use common::{BEST_EFFORT, docx_with_body, fonts};

#[test]
fn paragraph_borders_and_shading_share_one_frame() {
    let border = |side: &str, color: &str| {
        format!(r#"<w:{side} w:val="single" w:sz="8" w:space="4" w:color="{color}"/>"#)
    };
    let ppr = format!(
        r#"<w:pPr><w:pBdr>{}{}{}{}{}</w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="D9D9D9"/><w:spacing w:after="120"/></w:pPr>"#,
        border("top", "000000"),
        border("left", "000000"),
        border("bottom", "000000"),
        border("right", "000000"),
        border("between", "C00000"),
    );
    let body = format!(
        r#"<w:p>{ppr}<w:r><w:t>First</w:t></w:r></w:p><w:p>{ppr}<w:r><w:t>Second</w:t></w:r></w:p><w:p><w:pPr><w:pBdr><w:bottom w:val="double" w:sz="4" w:space="1" w:color="auto"/></w:pBdr></w:pPr><w:r><w:t>Heading</w:t></w:r></w:p>"#
    );
    let docx = docx_with_body(&body);
    let model = read_model(&docx).unwrap();
    assert!(model.unsupported.is_empty(), "{:?}", model.unsupported);
    let source = typst_source(&docx, &fonts()).unwrap();
    // The pair: one grey frame, the red line between them, the gap painted.
    assert_eq!(
        source.matches(r##"fill: rgb("#D9D9D9")"##).count(),
        2,
        "{source}"
    );
    assert_eq!(
        source.matches(r##"top: (paint: rgb("#C00000")"##).count(),
        1,
        "{source}"
    );
    assert!(
        source.contains("bottom: 6pt)"),
        "gap inside the frame: {source}"
    );
    assert_eq!(source.matches("#v(6pt, weak: true)").count(), 1, "{source}");
    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    assert!(
        rendered.approximations.contains(&"double-borders"),
        "{:?}",
        rendered.approximations
    );
}

#[test]
fn lone_lines_are_avoided_unless_widow_control_is_off() {
    let body = r#"<w:p><w:r><w:t>Default</w:t></w:r></w:p><w:p><w:pPr><w:widowControl/><w:keepLines/></w:pPr><w:r><w:t>Guarded</w:t></w:r></w:p><w:p><w:pPr><w:widowControl w:val="0"/></w:pPr><w:r><w:t>Off</w:t></w:r></w:p>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    let paragraphs: Vec<&str> = source
        .lines()
        .filter(|l| l.starts_with("#block("))
        .collect();
    assert_eq!(paragraphs.len(), 3, "{source}");
    // On unless turned off (as Word and LibreOffice lay it out): Typst's
    // own guard is lifted only for the paragraph that turns it off.
    assert!(!paragraphs[0].contains("costs:"));
    assert!(paragraphs[0].contains("breakable: true"));
    assert!(!paragraphs[1].contains("costs:"));
    assert!(paragraphs[1].contains("breakable: false"));
    assert!(paragraphs[2].contains("costs: (widow: 0%, orphan: 0%)"));
}

#[test]
fn tab_stops_align_text_with_leaders() {
    let body = r#"<w:p><w:pPr><w:tabs><w:tab w:val="center" w:pos="2400"/><w:tab w:val="right" w:leader="dot" w:pos="9638"/></w:tabs></w:pPr>
<w:r><w:t>Name</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>Middle</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>End</w:t></w:r></w:p>
<w:p><w:r><w:t>Plain</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>default stop</w:t></w:r></w:p>"#;
    let docx = docx_with_body(body);
    let strict = Options {
        mode: Mode::Strict,
        ..BEST_EFFORT
    };
    let rendered = convert(&docx, &fonts(), strict).unwrap();
    let source = &rendered.source;
    assert!(
        source.contains(r#"let stops = ((120pt, "center", none), (481.9pt, "right", "."))"#),
        "{source}"
    );
    assert!(source.contains("let stops = ()"), "{source}");
    // Each tab may move to the next line when its stop is past the end;
    // the pen follows wrapped text up to the line end (page width less
    // 90pt margins).
    assert_eq!(
        source.matches("bloomcast-tab(pen, w, stops, 36pt)").count(),
        6
    );
    assert_eq!(source.matches("let end = 415.3pt").count(), 2, "{source}");
    assert!(
        source.contains("pen = bloomcast-pen(pen + a, s, left, end)"),
        "{source}"
    );
    assert!(
        rendered.approximations.is_empty(),
        "{:?}",
        rendered.approximations
    );
}

#[test]
fn paragraph_stops_merge_with_style_stops() {
    use bloomcast_typst::model::{TabKind, TabLeader, TabStop, merge_tabs};
    let stop = |position, kind| TabStop {
        position,
        kind,
        leader: TabLeader::None,
    };
    let style = [stop(36.0, TabKind::Left), stop(200.0, TabKind::Right)];
    let paragraph = [stop(36.0, TabKind::Clear), stop(100.0, TabKind::Center)];
    let merged = merge_tabs(Some(&style), Some(&paragraph)).unwrap();
    let kinds: Vec<_> = merged.iter().map(|s| (s.position, s.kind)).collect();
    assert_eq!(
        kinds,
        [
            (36.0, TabKind::Clear),
            (100.0, TabKind::Center),
            (200.0, TabKind::Right)
        ]
    );
}

#[test]
fn a_word_wider_than_the_page_breaks_at_the_line_edge() {
    let dots = ".".repeat(600);
    let docx = docx_with_body(&format!("<w:p><w:r><w:t>{dots}</w:t></w:r></w:p>"));
    let rendered = convert(&docx, &fonts(), BEST_EFFORT).unwrap();
    // Mandatory breaks split it into lines no wider than the column.
    let breaks = rendered.source.matches('\u{2028}').count();
    assert!(breaks >= 2, "{}", rendered.source);
}

#[test]
fn a_paragraph_without_text_takes_its_tallest_run() {
    let docx = docx_with_body(
        r#"<w:p><w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:pPr><w:r><w:rPr><w:sz w:val="48"/></w:rPr><w:tab/></w:r></w:p><w:p><w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:pPr><w:r><w:rPr><w:sz w:val="48"/></w:rPr></w:r></w:p>"#,
    );
    let source = typst_source(&docx, &fonts()).unwrap();
    let edges: Vec<f64> = source
        .match_indices("top-edge: ")
        .filter_map(|(i, _)| source[i + 10..].split("pt").next()?.parse().ok())
        .collect();
    // The 24pt run with a tab sizes the first line; the empty run does not.
    assert_eq!(edges.len(), 2, "{source}");
    assert!(edges[0] > 2.0 * edges[1], "{edges:?}");
}

#[test]
fn spaces_ending_a_paragraph_do_not_wrap_its_line() {
    let docx = docx_with_body(r#"<w:p><w:r><w:t xml:space="preserve">Word   </w:t></w:r></w:p>"#);
    let source = typst_source(&docx, &fonts()).unwrap();
    assert!(source.contains(r#"#"Word""#), "{source}");
}

#[test]
fn centred_and_right_aligned_first_lines_keep_their_indent() {
    // Typst indents the first line of start-aligned text only; Word centres
    // the first line in what is left after the indent (4253 twips).
    let body = r#"<w:p><w:pPr><w:ind w:firstLine="4253"/><w:jc w:val="center"/></w:pPr><w:r><w:t>Centred</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLine="4253"/><w:jc w:val="right"/></w:pPr><w:r><w:t>Right</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLine="4253"/></w:pPr><w:r><w:t>Left</w:t></w:r></w:p>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    let paragraphs: Vec<&str> = source
        .lines()
        .filter(|l| l.starts_with("#block("))
        .collect();
    assert_eq!(paragraphs.len(), 3, "{source}");
    for centred_or_right in &paragraphs[..2] {
        assert!(
            centred_or_right.contains("first-line-indent: (amount: 0pt")
                && centred_or_right.contains("#par[#h(212.65pt)"),
            "{centred_or_right}"
        );
    }
    assert!(paragraphs[2].contains("first-line-indent: (amount: 212.65pt"));
    assert!(!paragraphs[2].contains("#h(212.65pt)"));
}

#[test]
fn nothing_after_a_page_break_takes_no_line() {
    // Word 2016 lays out no line for the empty rest of a paragraph after a
    // page break; a paragraph with pageBreakBefore keeps its line.
    let body = r#"<w:p><w:r><w:t>One</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Two</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Three</w:t></w:r><w:r><w:br w:type="page"/></w:r><w:r><w:t>Four</w:t></w:r></w:p><w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>"#;
    let document = read_model(&docx_with_body(body)).unwrap();
    let blocks: Vec<String> = document.sections[0]
        .blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph(p) => format!("p{}", p.inlines.len()),
            Block::PageBreak => "break".to_string(),
            _ => "other".to_string(),
        })
        .collect();
    assert_eq!(
        blocks,
        [
            "p1", "break", "p1", "break", "p1", "break", "p1", "break", "p0"
        ],
        "{blocks:?}"
    );
}

#[test]
fn the_pen_after_wrapped_text_is_measured_with_a_box_that_has_height() {
    // The pen is found by adding a box after the text until it wraps. A
    // line holding only an empty box has no height, so the wrap went unseen,
    // the pen stayed at the line start, and the tabs after wrapped text
    // pushed its last word onto a new line (measured against Word PDFs).
    let body = format!(
        r#"<w:p><w:r><w:t>{}</w:t></w:r><w:r><w:tab/><w:tab/></w:r></w:p>"#,
        "wrapping words ".repeat(30)
    );
    let source = typst_source(&docx_with_body(&body), &fonts()).unwrap();
    assert!(source.contains("#box(width: room)[\u{200B}]"), "{source}");
}

#[test]
fn a_last_line_of_tabs_keeps_its_height() {
    // Typst drops a paragraph's last line when it holds only spacing; Word
    // keeps a line of tabs, so each tab carries a zero-width character. A
    // page full of one-line paragraphs, the last ending in tabs: one tab
    // past the first line's stops is enough to need a second page.
    let plain = "<w:p><w:r><w:t>Line</w:t></w:r></w:p>";
    let pages = |body: &str| {
        convert(&docx_with_body(body), &fonts(), BEST_EFFORT)
            .unwrap()
            .pages
    };
    let per_page = (1..200)
        .find(|n| pages(&plain.repeat(n + 1)) > 1)
        .expect("a page holds fewer than 200 lines");
    let with_tabs = |count: usize| {
        let tabbed = format!(
            r#"<w:p><w:r><w:t>Start</w:t></w:r><w:r>{}</w:r></w:p>"#,
            "<w:tab/>".repeat(count)
        );
        pages(&(plain.repeat(per_page - 1) + &tabbed))
    };
    // About 13 default stops fit after the word; without the character the
    // second line was dropped until a third one started, about 13 later.
    let first_overflow = (1..40).find(|count| with_tabs(*count) == 2).unwrap();
    assert!(first_overflow <= 16, "{first_overflow} tabs");
}

#[test]
fn lines_break_one_at_a_time_and_words_with_slashes_stay_whole() {
    let body = r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:t>terms and/or conditions, either/ or, 1/2</w:t></w:r></w:p>"#;
    let source = typst_source(&docx_with_body(body), &fonts()).unwrap();
    // Word fills each line before the next, like Typst's simple breaking.
    assert!(source.contains(r#"linebreaks: "simple""#), "{source}");
    // Word keeps `a/b` on one line; a trailing slash is a word's end.
    assert!(
        source.contains(r##"#"terms "#box[#"and/or"]#" conditions, either/ or, "#box[#"1/2"]"##),
        "{source}"
    );
}
