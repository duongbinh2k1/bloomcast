//! A small element tree over quick-xml. Parts converted to PDF are read once
//! and walked many ways (styles, numbering, body), so a tree is simpler than a
//! streaming state machine here; parts are at most a few MB.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::Error;

/// Deepest nesting accepted (Word nests tables in cells; real files stay far below).
const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, Default)]
pub struct Element {
    /// Local name, prefix dropped (`w:p` → `p`).
    pub name: String,
    /// Attributes by local name, values decoded.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    /// An element made in code (a VML shape written as DrawingML).
    pub fn new(name: &str, attrs: &[(&str, String)], children: Vec<Element>) -> Self {
        Element {
            name: name.to_string(),
            attrs: attrs
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect(),
            children: children.into_iter().map(Node::Element).collect(),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// `w:val` of the child `name`, if present.
    pub fn child_val(&self, name: &str) -> Option<&str> {
        self.child(name).and_then(|c| c.attr("val"))
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// Concatenated text of the direct text children.
    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|node| match node {
                Node::Text(t) => Some(t.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }
}

pub fn parse(part: &str, xml: &[u8]) -> Result<Element, Error> {
    let mut reader = Reader::from_reader(xml);
    let mut stack: Vec<Element> = vec![Element::default()];
    let malformed = |message: String| Error::Malformed {
        part: part.to_string(),
        message,
    };
    loop {
        let event = reader.read_event().map_err(|e| malformed(e.to_string()))?;
        match event {
            Event::Start(e) => {
                if stack.len() > MAX_DEPTH {
                    return Err(malformed("elements nested too deeply".to_string()));
                }
                stack.push(element(&e));
            }
            Event::Empty(e) => {
                let done = element(&e);
                push(&mut stack, Node::Element(done));
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(malformed("unbalanced end tag".to_string()));
                }
                let done = stack.pop().unwrap_or_default();
                push(&mut stack, Node::Element(done));
            }
            Event::Text(e) => {
                let text = e.into_inner().into_owned();
                push_text(&mut stack, &text);
            }
            Event::CData(e) => {
                let text = e.into_inner().into_owned();
                push_text(&mut stack, &text);
            }
            Event::GeneralRef(e) => {
                let name = e.into_inner().into_owned();
                if let Some(c) = entity(&name) {
                    push_text(&mut stack, c.encode_utf8(&mut [0; 4]));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(malformed("unclosed element".to_string()));
    }
    let sentinel = stack.pop().unwrap_or_default();
    sentinel
        .children
        .into_iter()
        .find_map(|node| match node {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
        .ok_or_else(|| malformed("no root element".to_string()))
}

fn element(e: &quick_xml::events::BytesStart<'_>) -> Element {
    let attrs = e
        .attributes()
        .flatten()
        .map(|a| {
            let key = a.key.local_name().into_inner().to_string();
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_default();
            (key, value)
        })
        .collect();
    Element {
        name: e.local_name().into_inner().to_string(),
        attrs,
        children: Vec::new(),
    }
}

fn push(stack: &mut [Element], node: Node) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    }
}

fn push_text(stack: &mut [Element], text: &str) {
    let Some(parent) = stack.last_mut() else {
        return;
    };
    if let Some(Node::Text(last)) = parent.children.last_mut() {
        last.push_str(text);
    } else {
        parent.children.push(Node::Text(text.to_string()));
    }
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let code = if let Some(hex) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                name.strip_prefix('#')?.parse().ok()?
            };
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tree_with_entities_and_prefixes() {
        let root = parse(
            "t.xml",
            br#"<w:document xmlns:w="x"><w:p><w:r><w:t xml:space="preserve">a &amp; b&#x1EA1;</w:t></w:r><w:pPr><w:jc w:val="center"/></w:pPr></w:p></w:document>"#,
        )
        .unwrap();
        assert_eq!(root.name, "document");
        let p = root.child("p").unwrap();
        assert_eq!(p.child("pPr").unwrap().child_val("jc"), Some("center"));
        let t = p.child("r").unwrap().child("t").unwrap();
        assert_eq!(t.text(), "a & bạ");
        assert_eq!(t.attr("space"), Some("preserve"));
    }

    #[test]
    fn rejects_unbalanced_and_deep_input() {
        assert!(parse("t.xml", b"<a></b></a></c>").is_err());
        let deep = "<a>".repeat(MAX_DEPTH + 5);
        assert!(parse("t.xml", deep.as_bytes()).is_err());
    }
}
