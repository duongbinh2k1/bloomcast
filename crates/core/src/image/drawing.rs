//! `<w:drawing>` markup: a new inline picture for `{{%image}}` in text, and
//! the sample picture whose alt text holds the tag.

use std::ops::Range;

use quick_xml::escape::{escape, unescape};
use serde::{Deserialize, Serialize};

const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// An inline picture. Namespaces are declared locally so the part's root
/// need not declare them. `id` (of `wp:docPr`) should be unique in the
/// document; the render fixup still repairs duplicates within a part.
pub(crate) fn inline(rel_id: &str, (cx, cy): (u64, u64), name: &str, id: u32) -> String {
    let name = escape(name);
    format!(
        concat!(
            r#"<w:drawing><wp:inline xmlns:wp="{wp}" distT="0" distB="0" distL="0" distR="0">"#,
            r#"<wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>"#,
            r#"<wp:docPr id="{id}" name="{name}"/>"#,
            r#"<wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a="{a}" noChangeAspect="1"/></wp:cNvGraphicFramePr>"#,
            r#"<a:graphic xmlns:a="{a}"><a:graphicData uri="{pic}"><pic:pic xmlns:pic="{pic}">"#,
            r#"<pic:nvPicPr><pic:cNvPr id="0" name="{name}"/><pic:cNvPicPr/></pic:nvPicPr>"#,
            r#"<pic:blipFill><a:blip xmlns:r="{r}" r:embed="{rel_id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
            r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>"#,
            r#"</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#
        ),
        wp = WP,
        a = A,
        pic = PIC,
        r = R,
        cx = cx,
        cy = cy,
        name = name,
        rel_id = rel_id,
        id = id,
    )
}

/// A sample picture to swap: its `<w:drawing>` with the tag removed from the
/// alt text, and where the relationship id and sizes are written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub(crate) xml: Vec<u8>,
    /// Value of the picture's `r:embed`.
    pub(crate) embed: Range<usize>,
    /// Values of `cx` and `cy` of every extent (`wp:extent`, `a:ext`).
    pub(crate) extents: Vec<(Range<usize>, Range<usize>)>,
    /// The sample's own size (cx, cy) in EMU.
    pub(crate) size: (u64, u64),
}

impl Sample {
    /// Reads a `<w:drawing>` element whose alt text (`descr`) holds `tag`.
    pub(crate) fn read(drawing: &[u8], tag: &str) -> Result<Self, String> {
        let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
        let mut embed = None;
        let mut extents = Vec::new();
        let mut size = None;
        for (name, open) in start_tags(drawing) {
            let attrs = attributes(drawing, open.clone());
            let value = |wanted: &str| {
                attrs
                    .iter()
                    .find(|(n, _)| local(n) == wanted)
                    .map(|(_, v)| v.clone())
            };
            match local(name) {
                "docPr" | "cNvPr" => {
                    if let Some(range) = value("descr") {
                        let text = unescape(&String::from_utf8_lossy(&drawing[range.clone()]))
                            .map_err(|e| e.to_string())?
                            .into_owned();
                        let kept = text.replacen(tag, "", 1).trim().to_string();
                        edits.push((range, escape(&kept).into_owned().into_bytes()));
                    }
                }
                "blip" => embed = embed.or(value("embed")),
                "extent" | "ext" => {
                    if let (Some(cx), Some(cy)) = (value("cx"), value("cy")) {
                        let number = |r: &Range<usize>| {
                            std::str::from_utf8(&drawing[r.clone()])
                                .ok()?
                                .parse::<u64>()
                                .ok()
                        };
                        if size.is_none() {
                            size = number(&cx).zip(number(&cy));
                        }
                        extents.push((cx, cy));
                    }
                }
                _ => {}
            }
        }
        let embed =
            embed.ok_or("the image tag is in the alt text of something that is not a picture")?;
        let size = size.ok_or("the picture has no size (wp:extent, a:ext)")?;
        // Apply the alt text edit, shifting the recorded ranges after it.
        let mut xml = drawing.to_vec();
        let mut embed = embed;
        for (range, bytes) in edits.into_iter().rev() {
            let delta = bytes.len() as isize - range.len() as isize;
            let shift = |r: &mut Range<usize>| {
                if r.start >= range.end {
                    *r = r.start.saturating_add_signed(delta)..r.end.saturating_add_signed(delta);
                }
            };
            shift(&mut embed);
            for (cx, cy) in &mut extents {
                shift(cx);
                shift(cy);
            }
            xml.splice(range, bytes);
        }
        Ok(Self {
            xml,
            embed,
            extents,
            size,
        })
    }

    /// The sample showing the picture of relationship `rel_id` at `size`.
    pub(crate) fn render(&self, rel_id: &str, (cx, cy): (u64, u64)) -> Vec<u8> {
        let mut edits: Vec<(Range<usize>, String)> = vec![(self.embed.clone(), rel_id.to_string())];
        for (x, y) in &self.extents {
            edits.push((x.clone(), cx.to_string()));
            edits.push((y.clone(), cy.to_string()));
        }
        edits.sort_by_key(|(r, _)| r.start);
        let mut out = Vec::with_capacity(self.xml.len());
        let mut copied = 0;
        for (range, text) in edits {
            out.extend_from_slice(&self.xml[copied..range.start]);
            out.extend_from_slice(text.as_bytes());
            copied = range.end;
        }
        out.extend_from_slice(&self.xml[copied..]);
        out
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Qualified name and byte range of every start (or empty) tag.
fn start_tags(xml: &[u8]) -> Vec<(&str, Range<usize>)> {
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some(offset) = xml[at..].iter().position(|&b| b == b'<') {
        let start = at + offset;
        let Some(len) = xml[start..].iter().position(|&b| b == b'>') else {
            break;
        };
        let end = start + len + 1;
        let body = &xml[start + 1..end - 1];
        if body
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            let name_len = body
                .iter()
                .position(|b| b.is_ascii_whitespace() || *b == b'/')
                .unwrap_or(body.len());
            if let Ok(name) = std::str::from_utf8(&body[..name_len]) {
                tags.push((name, start..end));
            }
        }
        at = end;
    }
    tags
}

/// Attributes of the start tag at `open`: qualified name and value byte range.
fn attributes(xml: &[u8], open: Range<usize>) -> Vec<(String, Range<usize>)> {
    let tag = &xml[open.clone()];
    let mut attrs = Vec::new();
    let mut i = tag
        .iter()
        .position(|b| b.is_ascii_whitespace())
        .unwrap_or(tag.len());
    loop {
        while tag.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let name_start = i;
        while tag
            .get(i)
            .is_some_and(|b| !b.is_ascii_whitespace() && *b != b'=' && *b != b'/' && *b != b'>')
        {
            i += 1;
        }
        if i == name_start {
            break;
        }
        let name = String::from_utf8_lossy(&tag[name_start..i]).into_owned();
        while tag.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if tag.get(i) != Some(&b'=') {
            break;
        }
        i += 1;
        while tag.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let Some(&quote) = tag.get(i).filter(|q| **q == b'"' || **q == b'\'') else {
            break;
        };
        let value_start = i + 1;
        let Some(len) = tag[value_start..].iter().position(|b| *b == quote) else {
            break;
        };
        attrs.push((
            name,
            open.start + value_start..open.start + value_start + len,
        ));
        i = value_start + len + 1;
    }
    attrs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_with_both_quotes_and_spaces() {
        let xml = br#"<a:ext  cx = '12' cy="34"/>"#;
        let attrs = attributes(xml, 0..xml.len());
        let values: Vec<_> = attrs
            .iter()
            .map(|(n, r)| (n.as_str(), &xml[r.clone()]))
            .collect();
        assert_eq!(values, [("cx", &b"12"[..]), ("cy", &b"34"[..])]);
    }

    #[test]
    fn sample_alt_text_keeps_other_words() {
        let xml = br#"<w:drawing><wp:inline><wp:extent cx="10" cy="20"/><wp:docPr id="1" descr="Logo {{%logo}} here"/><a:blip r:embed="rId5"/></wp:inline></w:drawing>"#;
        let sample = Sample::read(xml, "{{%logo}}").unwrap();
        let out = String::from_utf8(sample.render("rIdNew", (30, 40))).unwrap();
        assert!(out.contains(r#"descr="Logo  here""#), "{out}");
        assert!(
            out.contains(r#"r:embed="rIdNew""#) && out.contains(r#"cx="30" cy="40""#),
            "{out}"
        );
        assert_eq!(sample.size, (10, 20));
    }
}
