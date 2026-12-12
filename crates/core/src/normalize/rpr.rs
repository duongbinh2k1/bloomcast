//! Comparing run properties while ignoring differences that do not change how text looks.

use quick_xml::Reader;
use quick_xml::events::Event;

/// Elements that differ between runs for reasons invisible to the reader.
const IGNORED: &[&str] = &["lang", "noProof", "proofErr", "webHidden"];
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
                if name == "rPr" || IGNORED.contains(&name.as_str()) {
                    continue;
                }
                let mut attrs: Vec<String> = e
                    .attributes()
                    .flatten()
                    .filter_map(|a| {
                        let key = a.key.local_name().into_inner().to_string();
                        let value = a.value.to_string();
                        let redundant = key.starts_with("rsid")
                            || (key == "val" && TRUE_VALUES.contains(&value.as_str()));
                        (!redundant).then(|| format!("{key}={value}"))
                    })
                    .collect();
                attrs.sort();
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
