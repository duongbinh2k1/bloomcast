//! Rich text (`{{~path}}`, `docs/04-template-syntax.md` §7): an HTML value
//! turned into formatted runs, or into paragraphs and tables when the tag
//! is alone in its paragraph.

mod html;
mod model;
mod props;
mod write;

pub(crate) use write::LinkId;

/// What compiling found around a `{{~…}}` tag.
pub(crate) struct Place<'a> {
    /// Content of the tag run's `w:rPr`.
    pub run: &'a [u8],
    /// Content of the paragraph's `w:pPr` when the tag is alone in its
    /// paragraph (the output replaces the whole paragraph).
    pub paragraph: Option<&'a [u8]>,
    /// Whether hyperlinks may be added (not inside a link or field already).
    pub links: bool,
    /// Width tables may take, in twips; 0 if unknown.
    pub width: u32,
}

/// The XML for `html` at `place`. Inside a paragraph it closes the tag's
/// `<w:t>` and run, adds its runs and reopens them; nothing when the value
/// has no text.
pub(crate) fn render(html: &str, place: &Place, link: &mut LinkId) -> Vec<u8> {
    let blocks = html::parse(html);
    let run = props::children(place.run);
    let context = write::Context {
        run: &run,
        links: place.links,
        width: place.width,
    };
    match place.paragraph {
        Some(paragraph) => write::paragraphs(&blocks, &context, &props::children(paragraph), link),
        None => {
            let runs = write::inline(&blocks, &context, link);
            if runs.is_empty() {
                return runs;
            }
            let mut out = b"</w:t></w:r>".to_vec();
            out.extend(runs);
            out.extend_from_slice(b"<w:r>");
            if !place.run.is_empty() {
                out.extend_from_slice(b"<w:rPr>");
                out.extend_from_slice(place.run);
                out.extend_from_slice(b"</w:rPr>");
            }
            out.extend_from_slice(br#"<w:t xml:space="preserve">"#);
            out
        }
    }
}

/// `text` as HTML that shows it literally.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}
