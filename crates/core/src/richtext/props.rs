//! Merging run and paragraph properties: the template's `w:rPr`/`w:pPr`
//! children with the ones rich text adds, in the order the schema requires
//! (Word refuses some files whose property children are out of order).

use quick_xml::Reader;
use quick_xml::events::Event;

/// `CT_RPr` children in schema order.
const RUN_ORDER: &[&str] = &[
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "rPrChange",
];

/// `CT_PPr` children in schema order.
const PARAGRAPH_ORDER: &[&str] = &[
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
];

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Run,
    Paragraph,
}

impl Kind {
    fn order(self) -> &'static [&'static str] {
        match self {
            Self::Run => RUN_ORDER,
            Self::Paragraph => PARAGRAPH_ORDER,
        }
    }

    fn wrapper(self) -> &'static str {
        match self {
            Self::Run => "w:rPr",
            Self::Paragraph => "w:pPr",
        }
    }
}

/// Top-level children of a properties element's content, as (local name, XML).
pub(crate) fn children(inner: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut reader = Reader::from_reader(inner);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut name = String::new();
    loop {
        let before = usize::try_from(reader.buffer_position()).unwrap_or(inner.len());
        let Ok(event) = reader.read_event() else {
            break;
        };
        let after = usize::try_from(reader.buffer_position()).unwrap_or(inner.len());
        match event {
            Event::Start(e) => {
                if depth == 0 {
                    start = before;
                    name = e.local_name().into_inner().to_string();
                }
                depth += 1;
            }
            Event::Empty(e) if depth == 0 => {
                out.push((
                    e.local_name().into_inner().to_string(),
                    inner[before..after].to_vec(),
                ));
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push((std::mem::take(&mut name), inner[start..after].to_vec()));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// The properties element for `base` (its children) with `remove` dropped
/// and `add` set (replacing a child of the same name), in schema order.
/// Empty when nothing is left.
pub(crate) fn merge(
    kind: Kind,
    base: &[(String, Vec<u8>)],
    remove: &[&str],
    add: &[(&str, String)],
) -> Vec<u8> {
    let order = kind.order();
    let rank = |name: &str| order.iter().position(|n| *n == name).unwrap_or(order.len());
    let mut merged: Vec<(&str, &[u8])> = base
        .iter()
        .filter(|(n, _)| !remove.contains(&n.as_str()) && !add.iter().any(|(a, _)| a == n))
        .map(|(n, xml)| (n.as_str(), xml.as_slice()))
        .collect();
    merged.extend(add.iter().map(|(n, xml)| (*n, xml.as_bytes())));
    // Stable: children the schema does not know keep their place at the end.
    merged.sort_by_key(|(n, _)| rank(n));
    if merged.is_empty() {
        return Vec::new();
    }
    let wrapper = kind.wrapper();
    let mut out = format!("<{wrapper}>").into_bytes();
    for (_, xml) in merged {
        out.extend_from_slice(xml);
    }
    out.extend_from_slice(format!("</{wrapper}>").as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_are_split_at_the_top_level() {
        let found = children(br#"<w:rFonts w:ascii="A"/><w:rPrChange w:id="1"><w:rPr><w:b/></w:rPr></w:rPrChange><w:sz w:val="20"/>"#);
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["rFonts", "rPrChange", "sz"]);
        assert_eq!(
            found[1].1,
            br#"<w:rPrChange w:id="1"><w:rPr><w:b/></w:rPr></w:rPrChange>"#
        );
    }

    #[test]
    fn added_children_go_in_schema_order_and_replace_their_namesake() {
        let base = children(br#"<w:rFonts w:ascii="A"/><w:b w:val="0"/><w:sz w:val="20"/>"#);
        let merged = merge(
            Kind::Run,
            &base,
            &[],
            &[
                ("u", r#"<w:u w:val="single"/>"#.into()),
                ("b", "<w:b/>".into()),
            ],
        );
        assert_eq!(
            String::from_utf8(merged).unwrap(),
            r#"<w:rPr><w:rFonts w:ascii="A"/><w:b/><w:sz w:val="20"/><w:u w:val="single"/></w:rPr>"#
        );
    }

    #[test]
    fn nothing_left_is_no_element() {
        let base = children(b"<w:numPr><w:ilvl w:val=\"0\"/></w:numPr>");
        assert!(merge(Kind::Paragraph, &base, &["numPr"], &[]).is_empty());
    }
}
