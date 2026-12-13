//! Rich text as WordprocessingML: runs to put in place of a tag inside a
//! paragraph, or whole paragraphs and tables in place of the paragraph that
//! holds only the tag.

use super::model::{Block, Inline, Para, ParaKind, Style, Table};
use super::props::{self, Kind};
use crate::render::write_text;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Font sizes of `h1`–`h3`, in half-points (16, 14 and 12 pt).
const HEADING_SIZES: [u32; 3] = [32, 28, 24];
/// Left indent per list level and the hanging part holding the marker, in twips.
const LIST_INDENT: usize = 720;
const LIST_HANGING: usize = 360;
const BULLETS: [&str; 3] = ["•", "◦", "▪"];
/// Width a new table's columns share when the width available is unknown,
/// in twips (about 16 cm).
const TABLE_WIDTH: usize = 9000;
const LINK_COLOR: &str = "0563C1";

/// Properties of the run and paragraph that held the tag.
pub(crate) struct Context<'a> {
    pub run: &'a [(String, Vec<u8>)],
    /// `false` inside a hyperlink or field already: links become plain text.
    pub links: bool,
    /// Width tables may take, in twips; 0 if unknown.
    pub width: u32,
}

/// Gives the relationship id of a hyperlink to `url`.
pub(crate) type LinkId<'a> = dyn FnMut(&str) -> String + 'a;

/// Text, breaks and tabs, with the formatting each piece adds.
enum Piece {
    Text(String, Style),
    Break,
    Tab,
}

/// Runs for a tag inside a paragraph. Paragraphs become line breaks, list
/// items get their marker as text, headings are bold, table cells are
/// separated by tabs and rows by line breaks.
pub(crate) fn inline(blocks: &[Block], context: &Context, link: &mut LinkId) -> Vec<u8> {
    let mut pieces = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Break);
        }
        match block {
            Block::Para(para) => inline_para(para, &mut pieces),
            Block::Table(table) => {
                for (r, row) in table.rows.iter().enumerate() {
                    if r > 0 {
                        pieces.push(Piece::Break);
                    }
                    for (c, cell) in row.iter().enumerate() {
                        if c > 0 {
                            pieces.push(Piece::Tab);
                        }
                        for (p, para) in cell.iter().enumerate() {
                            if p > 0 {
                                pieces.push(Piece::Text(" ".into(), Style::default()));
                            }
                            inline_para(para, &mut pieces);
                        }
                    }
                }
            }
        }
    }
    runs(&pieces, context, &[], link)
}

fn inline_para(para: &Para, pieces: &mut Vec<Piece>) {
    match para.kind {
        ParaKind::Body => {}
        ParaKind::Heading(_) => {
            for inline in &para.inlines {
                pieces.push(match inline {
                    Inline::Text(text, style) => Piece::Text(
                        text.clone(),
                        Style {
                            bold: true,
                            ..style.clone()
                        },
                    ),
                    Inline::Break => Piece::Break,
                });
            }
            return;
        }
        ParaKind::Item {
            ordered,
            number,
            level,
        } => {
            let marker = format!(
                "{}{} ",
                "    ".repeat(level),
                marker(ordered, number, level)
            );
            pieces.push(Piece::Text(marker, Style::default()));
        }
    }
    pieces.extend(para.inlines.iter().map(piece));
}

fn piece(inline: &Inline) -> Piece {
    match inline {
        Inline::Text(text, style) => Piece::Text(text.clone(), style.clone()),
        Inline::Break => Piece::Break,
    }
}

fn marker(ordered: bool, number: usize, level: usize) -> String {
    if ordered {
        format!("{number}.")
    } else {
        BULLETS[level % BULLETS.len()].to_string()
    }
}

/// Paragraphs and tables in place of the tag's paragraph, each paragraph
/// keeping its properties (`paragraph`: the children of its `w:pPr`).
pub(crate) fn paragraphs(
    blocks: &[Block],
    context: &Context,
    paragraph: &[(String, Vec<u8>)],
    link: &mut LinkId,
) -> Vec<u8> {
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Para(para) => block_para(&mut out, para, context, paragraph, link),
            Block::Table(table) => write_table(&mut out, table, context, link),
        }
    }
    // A cell, header or note must end with a paragraph, and an empty value
    // still leaves the paragraph (and its spacing) in place.
    if blocks.is_empty() || matches!(blocks.last(), Some(Block::Table(_))) {
        out.extend_from_slice(b"<w:p>");
        out.extend(props::merge(Kind::Paragraph, paragraph, &[], &[]));
        out.extend_from_slice(b"</w:p>");
    }
    out
}

fn block_para(
    out: &mut Vec<u8>,
    para: &Para,
    context: &Context,
    paragraph: &[(String, Vec<u8>)],
    link: &mut LinkId,
) {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut extra_run: Vec<(&str, String)> = Vec::new();
    let paragraph_props = match para.kind {
        ParaKind::Body => props::merge(Kind::Paragraph, paragraph, &[], &[]),
        ParaKind::Heading(level) => {
            let size = HEADING_SIZES[usize::from(level.clamp(1, 3)) - 1];
            extra_run.extend([
                ("b", "<w:b/>".to_string()),
                ("bCs", "<w:bCs/>".to_string()),
                ("sz", format!(r#"<w:sz w:val="{size}"/>"#)),
                ("szCs", format!(r#"<w:szCs w:val="{size}"/>"#)),
            ]);
            props::merge(
                Kind::Paragraph,
                paragraph,
                &[],
                &[("keepNext", "<w:keepNext/>".into())],
            )
        }
        ParaKind::Item {
            ordered,
            number,
            level,
        } => {
            pieces.push(Piece::Text(
                marker(ordered, number, level),
                Style::default(),
            ));
            pieces.push(Piece::Tab);
            let left = LIST_INDENT * (level + 1);
            props::merge(
                Kind::Paragraph,
                paragraph,
                &["numPr"],
                &[(
                    "ind",
                    format!(r#"<w:ind w:left="{left}" w:hanging="{LIST_HANGING}"/>"#),
                )],
            )
        }
    };
    pieces.extend(para.inlines.iter().map(piece));
    out.extend_from_slice(b"<w:p>");
    out.extend(paragraph_props);
    out.extend(runs(&pieces, context, &extra_run, link));
    out.extend_from_slice(b"</w:p>");
}

fn write_table(out: &mut Vec<u8>, table: &Table, context: &Context, link: &mut LinkId) {
    let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let border = r#"w:val="single" w:sz="4" w:space="0" w:color="auto""#;
    let total = match usize::try_from(context.width) {
        Ok(width) if width > 0 => width,
        _ => TABLE_WIDTH,
    };
    out.extend_from_slice(
        format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblW w:w="{total}" w:type="dxa"/><w:tblBorders>"#,
                r#"<w:top {b}/><w:left {b}/><w:bottom {b}/><w:right {b}/>"#,
                r#"<w:insideH {b}/><w:insideV {b}/></w:tblBorders>"#,
                r#"<w:tblLook w:val="0000"/></w:tblPr><w:tblGrid>"#
            ),
            b = border,
            total = total,
        )
        .as_bytes(),
    );
    let width = total / columns;
    for _ in 0..columns {
        out.extend_from_slice(format!(r#"<w:gridCol w:w="{width}"/>"#).as_bytes());
    }
    out.extend_from_slice(b"</w:tblGrid>");
    for row in table.rows.iter().filter(|r| !r.is_empty()) {
        out.extend_from_slice(b"<w:tr>");
        for c in 0..columns {
            out.extend_from_slice(
                format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr>"#).as_bytes(),
            );
            let cell = row.get(c).map(Vec::as_slice).unwrap_or_default();
            if cell.is_empty() {
                out.extend_from_slice(b"<w:p/>");
            }
            for para in cell {
                block_para(out, para, context, &[], link);
            }
            out.extend_from_slice(b"</w:tc>");
        }
        out.extend_from_slice(b"</w:tr>");
    }
    out.extend_from_slice(b"</w:tbl>");
}

/// Runs for `pieces`, grouping linked text into `w:hyperlink` elements.
fn runs(
    pieces: &[Piece],
    context: &Context,
    extra: &[(&str, String)],
    link: &mut LinkId,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut open_link: Option<&str> = None;
    for piece in pieces {
        let (style, body) = match piece {
            Piece::Text(text, style) => {
                let mut body = br#"<w:t xml:space="preserve">"#.to_vec();
                write_text(&mut body, text);
                body.extend_from_slice(b"</w:t>");
                (style, body)
            }
            Piece::Break => (&NO_STYLE, b"<w:br/>".to_vec()),
            Piece::Tab => (&NO_STYLE, b"<w:tab/>".to_vec()),
        };
        let url = style.link.as_deref().filter(|_| context.links);
        if open_link.is_some() && open_link != url {
            out.extend_from_slice(b"</w:hyperlink>");
            open_link = None;
        }
        if let Some(url) = url
            && open_link.is_none()
        {
            let id = link(url);
            out.extend_from_slice(
                format!(r#"<w:hyperlink xmlns:r="{R}" r:id="{id}" w:history="1">"#).as_bytes(),
            );
            open_link = Some(url);
        }
        out.extend_from_slice(b"<w:r>");
        out.extend(run_props(context.run, style, url.is_some(), extra));
        out.extend(body);
        out.extend_from_slice(b"</w:r>");
    }
    if open_link.is_some() {
        out.extend_from_slice(b"</w:hyperlink>");
    }
    out
}

static NO_STYLE: Style = Style {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    link: None,
};

fn run_props(
    base: &[(String, Vec<u8>)],
    style: &Style,
    linked: bool,
    extra: &[(&str, String)],
) -> Vec<u8> {
    let mut add: Vec<(&str, String)> = extra.to_vec();
    if style.bold {
        add.push(("b", "<w:b/>".into()));
        add.push(("bCs", "<w:bCs/>".into()));
    }
    if style.italic {
        add.push(("i", "<w:i/>".into()));
        add.push(("iCs", "<w:iCs/>".into()));
    }
    if style.strike {
        add.push(("strike", "<w:strike/>".into()));
    }
    if style.underline || linked {
        add.push(("u", r#"<w:u w:val="single"/>"#.into()));
    }
    if linked {
        add.push(("color", format!(r#"<w:color w:val="{LINK_COLOR}"/>"#)));
    }
    props::merge(Kind::Run, base, &[], &add)
}

#[cfg(test)]
mod tests {
    use super::super::html::parse;
    use super::*;

    fn context(run: &[(String, Vec<u8>)]) -> Context<'_> {
        Context {
            run,
            links: true,
            width: 0,
        }
    }

    fn no_links(_: &str) -> String {
        panic!("no link expected")
    }

    #[test]
    fn inline_runs_keep_the_template_run_properties() {
        let base = props::children(br#"<w:rFonts w:ascii="Arial"/><w:sz w:val="22"/>"#);
        let xml = inline(&parse("a <b>b</b>"), &context(&base), &mut no_links);
        assert_eq!(
            String::from_utf8(xml).unwrap(),
            concat!(
                r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">a </w:t></w:r>"#,
                r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:b/><w:bCs/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">b</w:t></w:r>"#
            )
        );
    }

    #[test]
    fn links_become_hyperlinks_unless_already_inside_one() {
        let blocks = parse(r#"see <a href="https://example.com">this <i>page</i></a>."#);
        let mut asked = Vec::new();
        let xml = inline(&blocks, &context(&[]), &mut |url: &str| {
            asked.push(url.to_string());
            "rIdL1".to_string()
        });
        let xml = String::from_utf8(xml).unwrap();
        assert_eq!(asked, ["https://example.com"]);
        assert_eq!(xml.matches("<w:hyperlink ").count(), 1);
        assert!(xml.contains(r#"r:id="rIdL1""#));
        assert!(xml.contains(r#"<w:color w:val="0563C1"/>"#));

        let plain = Context {
            run: &[],
            links: false,
            width: 0,
        };
        let xml = String::from_utf8(inline(&blocks, &plain, &mut no_links)).unwrap();
        assert!(!xml.contains("hyperlink"));
    }

    #[test]
    fn block_mode_writes_paragraphs_with_the_template_paragraph_properties() {
        let ppr = props::children(br#"<w:numPr><w:numId w:val="3"/></w:numPr><w:spacing w:after="120"/><w:jc w:val="both"/>"#);
        let blocks = parse("<h1>T</h1><p>x</p><ul><li>y</li></ul>");
        let xml =
            String::from_utf8(paragraphs(&blocks, &context(&[]), &ppr, &mut no_links)).unwrap();
        assert_eq!(xml.matches("<w:p>").count(), 3);
        // Heading: kept with the next paragraph, bold and larger.
        assert!(xml.starts_with(r#"<w:p><w:pPr><w:keepNext/><w:numPr>"#));
        assert!(xml.contains(r#"<w:sz w:val="32"/>"#));
        // List item: the template's numbering gives way to a hanging indent.
        assert!(xml.contains(
            r#"<w:pPr><w:spacing w:after="120"/><w:ind w:left="720" w:hanging="360"/><w:jc w:val="both"/></w:pPr>"#
        ));
        assert!(xml.contains("•</w:t></w:r><w:r><w:tab/></w:r>"));
    }

    #[test]
    fn a_table_last_is_followed_by_a_paragraph_and_short_rows_are_padded() {
        let blocks = parse("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>");
        let xml =
            String::from_utf8(paragraphs(&blocks, &context(&[]), &[], &mut no_links)).unwrap();
        assert_eq!(xml.matches("<w:tc>").count(), 4);
        assert_eq!(xml.matches("<w:gridCol ").count(), 2);
        assert!(xml.ends_with("</w:tbl><w:p></w:p>"));
    }

    #[test]
    fn an_empty_value_leaves_an_empty_paragraph() {
        let ppr = props::children(br#"<w:jc w:val="center"/>"#);
        let xml = paragraphs(&[], &context(&[]), &ppr, &mut no_links);
        assert_eq!(
            String::from_utf8(xml).unwrap(),
            r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr></w:p>"#
        );
    }
}
