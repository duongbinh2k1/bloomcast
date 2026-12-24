//! DOCX → DocModel. Reads the parts through `bloomcast-ooxml` (shared with core),
//! resolves styles, and records every feature outside the safe subset in
//! `Document::unsupported` instead of failing.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bloomcast_ooxml::{Limits, Package};
use unicode_normalization::UnicodeNormalization;

use crate::Error;
use crate::drawing::{self, Drawing};
use crate::drawingml::Design;
use crate::model::{
    Block, Columns, Document, FieldKind, HeaderFooters, Inline, PageSetup, Paragraph,
    ParagraphProps, RunProps, Section, SectionStart, Story,
};
use crate::numbering::{self, NumberRef, Numbering};
use crate::styles::{StyleSheet, ThemeFonts, paragraph_props, toggle, twips};
use crate::xml::{self, Element};

mod frames;
pub(crate) mod media;
mod shapes;
mod table;
mod vml;

pub fn read(docx: &[u8]) -> Result<Document, Error> {
    let package =
        Package::read(docx, &Limits::default()).map_err(|e| Error::Package(e.to_string()))?;
    let main = package
        .main_document()
        .map_err(|e| Error::Package(e.to_string()))?;
    let document = parse_part(&package, &main)?.ok_or_else(|| Error::Malformed {
        part: main.clone(),
        message: "missing main document part".to_string(),
    })?;
    let folder = main.rsplit_once('/').map_or("", |(dir, _)| dir);
    let styles = parse_part(&package, &format!("{folder}/styles.xml"))?;
    let theme = parse_part(&package, &format!("{folder}/theme/theme1.xml"))?;
    let sheet = StyleSheet::read(styles.as_ref(), ThemeFonts::read(theme.as_ref()));
    let numbering = parse_part(&package, &format!("{folder}/numbering.xml"))?;
    let numbering = Numbering::read(numbering.as_ref(), &sheet);
    let notes = |part: &str, name: &str| -> Result<HashMap<String, Element>, Error> {
        Ok(parse_part(&package, &format!("{folder}/{part}"))?
            .map(|root| {
                root.elements()
                    .filter(|e| e.name == name)
                    .filter_map(|e| Some((e.attr("id")?.to_string(), e.clone())))
                    .collect()
            })
            .unwrap_or_default())
    };
    let settings = parse_part(&package, &format!("{folder}/settings.xml"))?;
    let even_and_odd = settings
        .as_ref()
        .and_then(|settings| settings.child("evenAndOddHeaders").map(toggle))
        .unwrap_or(false);
    let endnote_pr = settings.as_ref().and_then(|s| s.child("endnotePr"));
    let mut reader = Reader::new(&sheet, numbering, &package, &main);
    reader.theme = package
        .part(&format!("{folder}/theme/theme1.xml"))
        .map(Into::into);
    reader.design = std::sync::Arc::new(Design::read(theme.as_ref(), None));
    reader.footnotes = notes("footnotes.xml", "footnote")?;
    reader.endnotes.notes = notes("endnotes.xml", "endnote")?;
    reader.endnotes.format = endnote_pr
        .and_then(|p| p.child_val("numFmt"))
        .map(str::to_string);
    reader.endnotes.next = endnote_pr
        .and_then(|p| p.child_val("numStart"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let default_tab = settings
        .as_ref()
        .and_then(|s| s.child_val("defaultTabStop"))
        .and_then(twips)
        .filter(|t| *t > 0.0)
        .unwrap_or(PageSetup::default().default_tab);
    let mut document = reader.document(&document)?;
    for section in &mut document.sections {
        section.page.even_and_odd = even_and_odd;
        section.page.default_tab = default_tab;
    }
    Ok(document)
}

/// Word allows at most 45 columns; more would only be a hostile file.
const MAX_COLUMNS: usize = 45;

/// Endnotes: Word collects them at the end of the document.
#[derive(Debug, Default)]
struct Endnotes {
    /// `endnotes.xml` by `w:id`.
    notes: HashMap<String, Element>,
    /// `w:endnotePr/w:numFmt` (Word's default: lower-case roman).
    format: Option<String>,
    next: i64,
    /// The number of the note being read, for its `w:endnoteRef` mark.
    mark: Option<String>,
    /// The notes read so far, in reference order.
    blocks: Vec<Block>,
}

/// A field being read: `w:fldChar` begin … separate … end.
#[derive(Debug, Default)]
struct OpenField {
    instruction: String,
    /// The field is drawn by Typst, so its cached result is skipped.
    replaced: bool,
    in_result: bool,
}

fn field_kind(instruction: &str) -> Option<FieldKind> {
    match instruction
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some(FieldKind::Page),
        "NUMPAGES" | "SECTIONPAGES" => Some(FieldKind::NumPages),
        _ => None,
    }
}

/// Internal relationships of `part`: id → target part.
fn relationships(package: &Package, part: &str) -> HashMap<String, String> {
    package
        .relationships_of(part)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.mode == bloomcast_ooxml::TargetMode::Internal)
        .map(|r| (r.id, r.target))
        .collect()
}

fn parse_part(package: &Package, name: &str) -> Result<Option<Element>, Error> {
    package
        .part(name)
        .map(|bytes| xml::parse(name, bytes))
        .transpose()
}

struct Reader<'a> {
    sheet: &'a StyleSheet,
    numbering: Numbering,
    package: &'a Package,
    /// Relationships (id → part) of the part being read.
    relationships: HashMap<String, String>,
    /// Images used so far: virtual path → bytes, and part → virtual path.
    files: BTreeMap<String, Vec<u8>>,
    media: HashMap<String, String>,
    fields: Vec<OpenField>,
    /// `footnotes.xml` by `w:id`.
    footnotes: HashMap<String, Element>,
    /// Inside a footnote: a reference there is ignored (Word allows none).
    in_footnote: bool,
    endnotes: Endnotes,
    /// The `w:sectPr` of the body paragraph just read: its section ends.
    section_end: Option<Element>,
    unsupported: BTreeSet<&'static str>,
    /// The theme part's bytes, for the charts' colours and fonts.
    theme: Option<std::sync::Arc<[u8]>>,
    /// The theme as shapes draw with it.
    design: std::sync::Arc<Design>,
}

impl<'a> Reader<'a> {
    fn new(sheet: &'a StyleSheet, numbering: Numbering, package: &'a Package, part: &str) -> Self {
        Self {
            sheet,
            numbering,
            package,
            relationships: relationships(package, part),
            files: BTreeMap::new(),
            media: HashMap::new(),
            fields: Vec::new(),
            footnotes: HashMap::new(),
            in_footnote: false,
            section_end: None,
            endnotes: Endnotes::default(),
            unsupported: BTreeSet::new(),
            theme: None,
            design: std::sync::Arc::new(Design::read(None, None)),
        }
    }

    /// The body, cut into sections: a paragraph's `w:sectPr` ends a
    /// section, the body's last `w:sectPr` describes the final one.
    fn document(mut self, document: &Element) -> Result<Document, Error> {
        let mut ended: Vec<(Vec<Block>, Element)> = Vec::new();
        let mut blocks = Vec::new();
        let mut last = None;
        if let Some(body) = document.child("body") {
            for child in body.elements() {
                if child.name == "sectPr" {
                    last = Some(child.clone());
                    continue;
                }
                self.block(child, &mut blocks);
                if let Some(sect) = self.section_end.take() {
                    ended.push((std::mem::take(&mut blocks), sect));
                }
            }
        }
        let body_relationships = self.relationships.clone();
        let mut sections: Vec<Section> = Vec::new();
        // No final `w:sectPr`: the last section takes Word's defaults.
        let last = (blocks, last.unwrap_or_default());
        for (blocks, sect) in ended.into_iter().chain([last]) {
            let (page, columns, references) = self.section(&sect);
            let (mut headers, mut footers) = (HeaderFooters::default(), HeaderFooters::default());
            for (is_header, kind, id) in references {
                let Some(story) = self.story(&body_relationships, &id)? else {
                    continue;
                };
                let set = if is_header {
                    &mut headers
                } else {
                    &mut footers
                };
                match kind.as_str() {
                    "first" => set.first = Some(story),
                    "even" => set.even = Some(story),
                    _ => set.default = Some(story),
                }
            }
            if let Some(previous) = sections.last() {
                headers = headers.inherit(&previous.headers);
                footers = footers.inherit(&previous.footers);
            }
            let start = match sect.child_val("type") {
                _ if sections.is_empty() => SectionStart::NextPage,
                Some("continuous") => SectionStart::Continuous,
                Some("evenPage") => SectionStart::EvenPage,
                Some("oddPage") => SectionStart::OddPage,
                _ => SectionStart::NextPage,
            };
            sections.push(Section {
                page,
                headers,
                footers,
                start,
                columns,
                blocks: frames::group(blocks),
            });
        }
        let (props, mark) = self.sheet.paragraph_style(None);
        let separator = Paragraph {
            props,
            mark,
            label: None,
            anchors: Vec::new(),
            tallest_run: None,
            inlines: Vec::new(),
        };
        Ok(Document {
            separator,
            sections,
            endnotes: frames::group(std::mem::take(&mut self.endnotes.blocks)),
            files: self.files,
            unsupported: self.unsupported,
        })
    }

    /// The blocks of the header or footer part relationship `id` names.
    fn story(
        &mut self,
        body_relationships: &HashMap<String, String>,
        id: &str,
    ) -> Result<Option<Story>, Error> {
        let Some(part) = body_relationships.get(id) else {
            return Ok(None);
        };
        let Some(root) = parse_part(self.package, part)? else {
            return Ok(None);
        };
        self.relationships = relationships(self.package, part);
        let mut story = Vec::new();
        for child in root.elements() {
            self.block(child, &mut story);
        }
        self.relationships = body_relationships.clone();
        Ok(Some(Story {
            blocks: frames::group(story),
            height: None,
        }))
    }

    /// Page setup and the header/footer references: (header?, type, r:id).
    fn section(&mut self, sect: &Element) -> (PageSetup, Columns, Vec<(bool, String, String)>) {
        let mut page = PageSetup::default();
        if let Some(size) = sect.child("pgSz")
            && let (Some(w), Some(h)) = (
                size.attr("w").and_then(twips),
                size.attr("h").and_then(twips),
            )
        {
            page.width = w;
            page.height = h;
        }
        if let Some(margin) = sect.child("pgMar") {
            let get = |k: &str| margin.attr(k).and_then(twips);
            page.exact_top = get("top").is_some_and(|top| top < 0.0);
            page.exact_bottom = get("bottom").is_some_and(|bottom| bottom < 0.0);
            page.margin_top = get("top").map_or(page.margin_top, f64::abs);
            page.margin_bottom = get("bottom").map_or(page.margin_bottom, f64::abs);
            page.margin_left = get("left").unwrap_or(page.margin_left);
            page.margin_right = get("right").unwrap_or(page.margin_right);
            page.header_distance = get("header").map_or(page.header_distance, f64::abs);
            page.footer_distance = get("footer").map_or(page.footer_distance, f64::abs);
        }
        page.title_page = sect.child("titlePg").is_some_and(toggle);
        page.number_start = sect
            .child("pgNumType")
            .and_then(|n| n.attr("start"))
            .and_then(|v| v.parse().ok());
        let mut columns = Columns::default();
        let mut references = Vec::new();
        for child in sect.elements() {
            match child.name.as_str() {
                "headerReference" | "footerReference" => {
                    if let Some(id) = child.attr("id") {
                        references.push((
                            child.name == "headerReference",
                            child.attr("type").unwrap_or("default").to_string(),
                            id.to_string(),
                        ));
                    }
                }
                "cols" => columns = self.columns(child),
                _ => {}
            }
        }
        (page, columns, references)
    }

    /// `w:cols`, with each `w:col` of columns of unequal widths.
    fn columns(&mut self, cols: &Element) -> Columns {
        let defaults = Columns::default();
        let count = cols
            .attr("num")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, MAX_COLUMNS);
        let mut unequal = Vec::new();
        if count > 1
            && cols
                .attr("equalWidth")
                .is_some_and(|v| v == "0" || v == "false")
        {
            unequal = cols
                .elements()
                .filter(|e| e.name == "col")
                .take(count)
                .map(|col| {
                    let width = col.attr("w").and_then(twips).unwrap_or(0.0);
                    (width, col.attr("space").and_then(twips).unwrap_or(0.0))
                })
                .collect();
            if unequal.len() < count || unequal.iter().any(|(width, _)| *width <= 0.0) {
                self.unsupported.insert("unequal-columns");
                unequal.clear();
            }
        }
        Columns {
            count,
            unequal,
            gap: cols.attr("space").and_then(twips).unwrap_or(defaults.gap),
            separator: cols
                .attr("sep")
                .is_some_and(|v| v == "1" || v == "true" || v == "on"),
        }
    }

    fn block(&mut self, element: &Element, out: &mut Vec<Block>) {
        match element.name.as_str() {
            "p" => self.paragraph(element, out),
            "tbl" => out.push(self.table_block(element)),
            "sdt" => {
                if let Some(content) = element.child("sdtContent") {
                    for child in content.elements() {
                        self.block(child, out);
                    }
                }
            }
            "customXml" | "ins" | "smartTag" => {
                for child in element.elements() {
                    self.block(child, out);
                }
            }
            "altChunk" => {
                self.unsupported.insert("alt-chunks");
            }
            _ => {}
        }
    }

    fn paragraph(&mut self, p: &Element, out: &mut Vec<Block>) {
        let ppr = p.child("pPr");
        let style_id = ppr.and_then(|ppr| ppr.child_val("pStyle"));
        let (style_paragraph, style_run) = self.sheet.paragraph_style(style_id);
        let direct = ppr.map(paragraph_props).unwrap_or_default();
        // Direct numbering sits between the style and direct formatting;
        // numbering from the style sits under the style's own indents.
        let direct_number = ppr
            .and_then(|ppr| ppr.child("numPr"))
            .and_then(NumberRef::read);
        let number = match &direct_number {
            Some(n) => Some(n.clone()),
            None => self.sheet.paragraph_number(style_id),
        }
        .filter(|n| !n.is_none());
        let list = number
            .as_ref()
            .and_then(|n| self.numbering.paragraph_props(n))
            .unwrap_or_default();
        let props = if direct_number.is_some() {
            style_paragraph.overlay(&list).overlay(&direct)
        } else {
            list.overlay(&style_paragraph).overlay(&direct)
        };
        if let Some(sect) = ppr.and_then(|ppr| ppr.child("sectPr")) {
            self.section_end = Some(sect.clone());
        }
        let mark = ppr
            .and_then(|ppr| ppr.child("rPr"))
            .map_or(style_run.clone(), |rpr| {
                style_run.overlay(&self.sheet.run_props(rpr))
            });
        if props.page_break_before == Some(true) {
            out.push(Block::PageBreak);
        }
        let label = number
            .as_ref()
            .and_then(|n| self.numbering.next(n, &mark))
            .map(Box::new);
        let mut current = Paragraph {
            props: props.clone(),
            mark,
            label,
            anchors: Vec::new(),
            tallest_run: None,
            inlines: Vec::new(),
        };
        let before = out.len();
        self.inlines(p, &style_run, &mut current, out);
        // Nothing after a page or column break inside the paragraph: Word
        // 2016 (compatibility mode 15) lays out no line for the empty rest,
        // checked by line positions against its PDFs. A paragraph that only
        // has `pageBreakBefore` is not this: its line opens the new page.
        let broke_last =
            out.len() > before && matches!(out.last(), Some(Block::PageBreak | Block::ColumnBreak));
        if broke_last && current.inlines.is_empty() && current.anchors.is_empty() {
            return;
        }
        out.push(Block::Paragraph(current));
    }

    /// Walks the paragraph's inline content; a page break ends the current
    /// paragraph part and starts a continuation (as Word lays it out).
    fn inlines(
        &mut self,
        container: &Element,
        base: &RunProps,
        current: &mut Paragraph,
        out: &mut Vec<Block>,
    ) {
        for child in container.elements() {
            match child.name.as_str() {
                "r" => self.run(child, base, current, out),
                "fldSimple" => {
                    match child.attr("instr").and_then(field_kind) {
                        Some(kind) => current.inlines.push(Inline::Field {
                            kind,
                            props: base.clone(),
                        }),
                        // Other fields show their cached result, as Word
                        // does until they are updated.
                        None => self.inlines(child, base, current, out),
                    }
                }
                "hyperlink" | "ins" | "smartTag" | "customXml" | "dir" | "bdo" => {
                    self.inlines(child, base, current, out);
                }
                "AlternateContent" => {
                    if let Some(fallback) = child.child("Fallback") {
                        self.inlines(fallback, base, current, out);
                    }
                }
                "sdt" => {
                    if let Some(content) = child.child("sdtContent") {
                        self.inlines(content, base, current, out);
                    }
                }
                "oMath" | "oMathPara" => {
                    self.unsupported.insert("equations");
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, r: &Element, base: &RunProps, current: &mut Paragraph, out: &mut Vec<Block>) {
        let rpr = r.child("rPr");
        let character = self
            .sheet
            .character_style(rpr.and_then(|rpr| rpr.child_val("rStyle")));
        let mut props = base.overlay(&character);
        if let Some(rpr) = rpr {
            props = props.overlay(&self.sheet.run_props(rpr));
            if rpr.child("vanish").is_some_and(toggle) {
                return;
            }
        }
        // A run with nothing in it does not size the line.
        let holds_something = r.elements().any(|e| e.name != "rPr");
        let taller = holds_something
            && current
                .tallest_run
                .as_ref()
                .is_none_or(|t| props.size_or_default() > t.size_or_default());
        if taller {
            current.tallest_run = Some(props.clone());
        }
        self.run_content(r, &props, current, out);
    }

    fn run_content(
        &mut self,
        r: &Element,
        props: &RunProps,
        current: &mut Paragraph,
        out: &mut Vec<Block>,
    ) {
        let props = props.clone();
        for child in r.elements() {
            if self.fields.iter().any(|f| f.replaced && f.in_result) && child.name != "fldChar" {
                continue;
            }
            match child.name.as_str() {
                "t" => push_text(current, &child.text(), &props),
                "tab" | "ptab" => current.inlines.push(Inline::Tab(props.clone())),
                "br" | "cr" => match child.attr("type") {
                    Some(kind @ ("page" | "column")) => {
                        let rest = Paragraph {
                            props: ParagraphProps {
                                space_before: Some(0.0),
                                page_break_before: None,
                                ..current.props.clone()
                            },
                            mark: current.mark.clone(),
                            label: None,
                            anchors: Vec::new(),
                            inlines: Vec::new(),
                            tallest_run: None,
                        };
                        let done = std::mem::replace(current, rest);
                        if !done.inlines.is_empty() {
                            out.push(Block::Paragraph(done));
                        }
                        out.push(if kind == "page" {
                            Block::PageBreak
                        } else {
                            Block::ColumnBreak
                        });
                    }
                    _ => current.inlines.push(Inline::LineBreak),
                },
                "noBreakHyphen" => push_text(current, "\u{2011}", &props),
                "sym" => {
                    self.unsupported.insert("symbols");
                }
                "drawing" => self.drawing(child, current),
                // A drawing with a fallback (VML for older Words): drawn from
                // the drawing itself when this backend reads it.
                "AlternateContent" => {
                    let drawn = child
                        .child("Choice")
                        .and_then(|choice| choice.child("drawing"))
                        .filter(|d| !matches!(drawing::read(d), Drawing::Other));
                    match (drawn, child.child("Fallback")) {
                        (Some(drawn), _) => self.drawing(drawn, current),
                        (None, Some(fallback)) => self.run_content(fallback, &props, current, out),
                        (None, None) => {
                            self.unsupported.insert("shapes");
                        }
                    }
                }
                "pict" | "object" => self.vml(child, current),
                "footnoteReference" => {
                    if let Some(note) = self.footnote(child) {
                        current.inlines.push(note);
                    }
                }
                "endnoteReference" => self.endnote(child, &props, current),
                "endnoteRef" => {
                    if let Some(mark) = self.endnotes.mark.clone() {
                        push_text(current, &mark, &props);
                    }
                }
                "fldChar" => match child.attr("fldCharType") {
                    Some("begin") => self.fields.push(OpenField::default()),
                    Some("separate") => {
                        if let Some(field) = self.fields.last_mut() {
                            field.in_result = true;
                            if let Some(kind) = field_kind(&field.instruction) {
                                field.replaced = true;
                                current.inlines.push(Inline::Field {
                                    kind,
                                    props: props.clone(),
                                });
                            }
                        }
                    }
                    Some("end") => {
                        if let Some(field) = self.fields.pop()
                            && !field.replaced
                            && !field.in_result
                            && let Some(kind) = field_kind(&field.instruction)
                        {
                            current.inlines.push(Inline::Field {
                                kind,
                                props: props.clone(),
                            });
                        }
                    }
                    _ => {}
                },
                "instrText" => {
                    if let Some(field) = self.fields.last_mut() {
                        field.instruction.push_str(&child.text());
                    }
                }
                _ => {}
            }
        }
    }

    /// The note a `w:footnoteReference` points at, read like body content.
    fn footnote(&mut self, reference: &Element) -> Option<Inline> {
        if self.in_footnote
            || reference
                .attr("customMarkFollows")
                .is_some_and(|v| v == "1" || v == "true")
        {
            self.unsupported.insert("footnotes");
            return None;
        }
        let Some(note) = reference
            .attr("id")
            .and_then(|id| self.footnotes.get(id))
            .cloned()
        else {
            self.unsupported.insert("footnotes");
            return None;
        };
        self.in_footnote = true;
        let mut blocks = Vec::new();
        for child in note.elements() {
            self.block(child, &mut blocks);
        }
        self.in_footnote = false;
        Some(Inline::Footnote(blocks))
    }
}

impl Reader<'_> {
    /// The number of a `w:endnoteReference`, in its run's formatting; the
    /// note itself is read now and kept for the end of the document.
    fn endnote(&mut self, reference: &Element, props: &RunProps, current: &mut Paragraph) {
        let custom = reference
            .attr("customMarkFollows")
            .is_some_and(|v| v == "1" || v == "true");
        let note = reference
            .attr("id")
            .and_then(|id| self.endnotes.notes.get(id))
            .cloned();
        let (false, false, Some(note)) = (self.in_footnote, custom, note) else {
            self.unsupported.insert("endnotes");
            return;
        };
        let number = numbering::note_number(
            self.endnotes.format.as_deref(),
            "lowerRoman",
            self.endnotes.next,
        );
        self.endnotes.next += 1;
        push_text(current, &number, props);
        self.in_footnote = true;
        self.endnotes.mark = Some(number);
        let mut blocks = Vec::new();
        for child in note.elements() {
            self.block(child, &mut blocks);
        }
        self.endnotes.mark = None;
        self.in_footnote = false;
        self.endnotes.blocks.append(&mut blocks);
    }
}

fn push_text(paragraph: &mut Paragraph, text: &str, props: &RunProps) {
    if text.is_empty() {
        return;
    }
    let text: String = text.nfc().collect();
    if let Some(Inline::Text {
        text: last,
        props: last_props,
    }) = paragraph.inlines.last_mut()
        && last_props == props
    {
        last.push_str(&text);
        return;
    }
    paragraph.inlines.push(Inline::Text {
        text,
        props: props.clone(),
    });
}
