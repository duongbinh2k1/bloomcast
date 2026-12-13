//! Comparing run properties while ignoring differences that do not change how text looks.

use quick_xml::Reader;
use quick_xml::events::Event;

/// Elements that differ between runs for reasons invisible to the reader.
const IGNORED: &[&str] = &["lang", "noProof", "proofErr", "webHidden"];
/// Attributes of a DrawingML `a:rPr` that do not change how text looks.
const IGNORED_ATTRIBUTES: &[&str] = &[
    "lang", "altLang", "dirty", "err", "noProof", "smtClean", "smtId",
];
/// `w:val` values meaning "on" for toggle properties (`<w:b/>` ≡ `<w:b w:val="1"/>`).
const TRUE_VALUES: &[&str] = &["1", "true", "on"];

/// Canonical form of a `<w:rPr>` element (`None` = no properties).
pub(super) fn canonical(rpr: Option<&[u8]>) -> Vec<String> {
    let Some(xml) = rpr else { return Vec::new() };
    let mut reader = Reader::from_reader(xml);
    let mut items = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = e.local_name().into_inner().to_string();
                if IGNORED.contains(&name.as_str()) {
                    continue;
                }
                let mut attrs: Vec<String> = e
                    .attributes()
                    .flatten()
                    .filter_map(|a| {
                        let key = a.key.local_name().into_inner().to_string();
                        let value = a.value.to_string();
                        let redundant = key.starts_with("rsid")
                            || (name == "rPr" && IGNORED_ATTRIBUTES.contains(&key.as_str()))
                            || (key == "val" && TRUE_VALUES.contains(&value.as_str()));
                        (!redundant).then(|| format!("{key}={value}"))
                    })
                    .collect();
                attrs.sort();
                if name == "rPr" && attrs.is_empty() {
                    continue;
                }
                items.push(format!("{name}[{}]", attrs.join(",")));
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
    items.sort();
    items
}

#[cfg(test)]
mod tests {
    use super::canonical;

    #[test]
    fn drawingml_run_attributes_count() {
        let a = canonical(Some(br#"<a:rPr lang="vi-VN" dirty="0" b="1"/>"#));
        let b = canonical(Some(br#"<a:rPr b="1" lang="en-US"/>"#));
        assert_eq!(a, b);
        assert_ne!(a, canonical(Some(br#"<a:rPr lang="vi-VN"/>"#)));
        assert_eq!(
            canonical(Some(br#"<a:rPr lang="vi-VN"/>"#)),
            canonical(None)
        );
    }

    #[test]
    fn ignores_language_proofing_and_true_values() {
        let a = canonical(Some(br#"<w:rPr><w:b/><w:lang w:val="vi-VN"/></w:rPr>"#));
        let b = canonical(Some(br#"<w:rPr><w:noProof/><w:b w:val="true"/></w:rPr>"#));
        assert_eq!(a, b);
        assert_eq!(
            canonical(Some(b"<w:rPr><w:lang w:val=\"x\"/></w:rPr>")),
            canonical(None)
        );
    }

    #[test]
    fn sees_visible_differences() {
        let plain = canonical(None);
        assert_ne!(plain, canonical(Some(b"<w:rPr><w:b/></w:rPr>")));
        assert_ne!(
            canonical(Some(br#"<w:rPr><w:sz w:val="20"/></w:rPr>"#)),
            canonical(Some(br#"<w:rPr><w:sz w:val="28"/></w:rPr>"#))
        );
    }
}
