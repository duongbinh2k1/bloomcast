//! DOCX → DocModel. Reads the parts through `docgen-ooxml` (shared with core),
//! resolves styles, and records every feature outside the safe subset in
//! `Document::unsupported` instead of failing.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use docgen_ooxml::{Limits, Package};
use unicode_normalization::UnicodeNormalization;

use crate::Error;
use crate::drawing::{self, Drawing};
use crate::model::{
    Align, Anchor, Block, Cell, CellAlign, Document, FieldKind, Floating, HeaderFooters, Image,
    Inline, PageSetup, Paragraph, ParagraphProps, Row, RunProps, Table,
};
use crate::numbering::{NumberRef, Numbering};
use crate::styles::{
    StyleSheet, ThemeFonts, cell_borders, paragraph_props, table_borders, toggle, twips,
};
use crate::xml::{self, Element};

/// Word's default left/right cell margin (0.08").
const DEFAULT_CELL_PADDING: f64 = 5.4;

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
    let notes = parse_part(&package, &format!("{folder}/footnotes.xml"))?
        .map(|root| {
            root.elements()
                .filter(|e| e.name == "footnote")
                .filter_map(|e| Some((e.attr("id")?.to_string(), e.clone())))
                .collect()
        })
        .unwrap_or_default();
    let even_and_odd = parse_part(&package, &format!("{folder}/settings.xml"))?
        .and_then(|settings| settings.child("evenAndOddHeaders").map(toggle))
        .unwrap_or(false);
    let mut reader = Reader::new(&sheet, numbering, &package, &main);
    reader.footnotes = notes;
    let mut document = reader.document(&document)?;
    document.page.even_and_odd = even_and_odd;
    Ok(document)
}

/// Image formats Typst can draw, by file extension.
const IMAGE_FORMATS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "svg", "webp"];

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
        .filter(|r| r.mode == docgen_ooxml::TargetMode::Internal)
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
    unsupported: BTreeSet<&'static str>,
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
            unsupported: BTreeSet::new(),
        }
    }

    fn document(mut self, document: &Element) -> Result<Document, Error> {
        let mut blocks = Vec::new();
        let mut page = PageSetup::default();
        let mut references = Vec::new();
        if let Some(body) = document.child("body") {
            for child in body.elements() {
                if child.name == "sectPr" {
                    (page, references) = self.section(child);
                } else {
                    self.block(child, &mut blocks);
                }
            }
        }
        let mut headers = HeaderFooters::default();
        let mut footers = HeaderFooters::default();
        let body_relationships = self.relationships.clone();
        for (is_header, kind, id) in references {
            let Some(part) = body_relationships.get(&id) else {
                continue;
            };
            let Some(root) = parse_part(self.package, part)? else {
                continue;
            };
            self.relationships = relationships(self.package, part);
            let mut story = Vec::new();
            for child in root.elements() {
                self.block(child, &mut story);
            }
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
        Ok(Document {
            page,
            blocks,
            headers,
            footers,
            files: self.files,
            unsupported: self.unsupported,
        })
    }

    /// Page setup and the header/footer references: (header?, type, r:id).
    fn section(&mut self, sect: &Element) -> (PageSetup, Vec<(bool, String, String)>) {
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
                "cols" if child.attr("num").and_then(|n| n.parse::<u32>().ok()) > Some(1) => {
                    self.unsupported.insert("columns");
                }
                _ => {}
            }
        }
        (page, references)
    }

    fn block(&mut self, element: &Element, out: &mut Vec<Block>) {
        match element.name.as_str() {
            "p" => self.paragraph(element, out),
            "tbl" => out.push(Block::Table(self.table(element))),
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
        if let Some(ppr) = ppr {
            if ppr.child("sectPr").is_some() {
                self.unsupported.insert("sections");
            }
            if ppr.child("framePr").is_some() {
                self.unsupported.insert("frames");
            }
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
            inlines: Vec::new(),
        };
        self.inlines(p, &style_run, &mut current, out);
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
                "tab" | "ptab" => current.inlines.push(Inline::Tab),
                "br" | "cr" => match child.attr("type") {
                    Some("page") => {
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
                        };
                        let done = std::mem::replace(current, rest);
                        if !done.inlines.is_empty() {
                            out.push(Block::Paragraph(done));
                        }
                        out.push(Block::PageBreak);
                    }
                    Some("column") => {
                        self.unsupported.insert("columns");
                    }
                    _ => current.inlines.push(Inline::LineBreak),
                },
                "noBreakHyphen" => push_text(current, "\u{2011}", &props),
                "sym" => {
                    self.unsupported.insert("symbols");
                }
                "drawing" => self.drawing(child, current),
                // A shape with a fallback: a straight line is drawn from the
                // shape itself (its fallback picture is often blank), any
                // other shape from its fallback.
                "AlternateContent" => {
                    let line = child
                        .child("Choice")
                        .and_then(|choice| choice.child("drawing"))
                        .filter(|d| matches!(drawing::read(d), Drawing::Line(..)));
                    match (line, child.child("Fallback")) {
                        (Some(line), _) => self.drawing(line, current),
                        (None, Some(fallback)) => self.run_content(fallback, &props, current, out),
                        (None, None) => {
                            self.unsupported.insert("shapes");
                        }
                    }
                }
                "pict" | "object" => {
                    self.unsupported.insert("shapes");
                }
                "footnoteReference" => {
                    if let Some(note) = self.footnote(child) {
                        current.inlines.push(note);
                    }
                }
                "endnoteReference" => {
                    self.unsupported.insert("endnotes");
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

    /// A picture in the line or anchored to the paragraph; shapes and
    /// formats Typst cannot draw are reported.
    fn drawing(&mut self, element: &Element, current: &mut Paragraph) {
        let picture = match drawing::read(element) {
            Drawing::Picture(picture) => picture,
            Drawing::Line(line, (horizontal, vertical)) => {
                current.anchors.push(Anchor {
                    content: Floating::Line(line),
                    horizontal,
                    vertical,
                });
                return;
            }
            Drawing::Other => {
                self.unsupported.insert("shapes");
                return;
            }
        };
        let Some(path) = self.image_file(&picture.embed) else {
            self.unsupported.insert("images");
            return;
        };
        if picture.wraps_text {
            self.unsupported.insert("text-wrap");
        }
        let image = Image {
            path,
            width: picture.width,
            height: picture.height,
        };
        match picture.anchor {
            None => current.inlines.push(Inline::Image(image)),
            Some((horizontal, vertical)) => current.anchors.push(Anchor {
                content: Floating::Image(image),
                horizontal,
                vertical,
            }),
        }
    }

    /// The virtual path of the image a relationship points at, registering
    /// its bytes on first use; `None` for a missing part or other format.
    fn image_file(&mut self, id: &str) -> Option<String> {
        let part = self.relationships.get(id)?;
        if let Some(path) = self.media.get(part) {
            return Some(path.clone());
        }
        let extension = part.rsplit_once('.')?.1.to_ascii_lowercase();
        if !IMAGE_FORMATS.contains(&extension.as_str()) {
            return None;
        }
        let bytes = self.package.part(part)?.to_vec();
        let path = format!("media/{}.{extension}", self.files.len() + 1);
        self.files.insert(path.clone(), bytes);
        self.media.insert(part.clone(), path.clone());
        Some(path)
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

    fn table(&mut self, tbl: &Element) -> Table {
        let tblpr = tbl.child("tblPr");
        let columns: Vec<f64> = tbl
            .child("tblGrid")
            .map(|grid| {
                grid.elements()
                    .filter(|c| c.name == "gridCol")
                    .map(|c| c.attr("w").and_then(twips).unwrap_or(0.0))
                    .collect()
            })
            .unwrap_or_default();
        let direct_borders = tblpr.and_then(|p| p.child("tblBorders"));
        let borders = match direct_borders {
            Some(b) => table_borders(b),
            None => self
                .sheet
                .table_borders(tblpr.and_then(|p| p.child_val("tblStyle"))),
        };
        let cell_padding = tblpr
            .and_then(|p| p.child("tblCellMar"))
            .and_then(|m| m.child("left").or_else(|| m.child("start")))
            .and_then(|l| l.attr("w"))
            .and_then(twips)
            .unwrap_or(DEFAULT_CELL_PADDING);
        let align = match tblpr.and_then(|p| p.child_val("jc")) {
            Some("center") => Align::Center,
            Some("right" | "end") => Align::Right,
            _ => Align::Left,
        };
        // Word 2013+ measures the indent to the table's edge; only fixed
        // widths are understood (a percentage indent is rare).
        let indent = tblpr
            .and_then(|p| p.child("tblInd"))
            .filter(|i| i.attr("type").is_none_or(|t| t == "dxa"))
            .and_then(|i| i.attr("w"))
            .and_then(twips)
            .unwrap_or(0.0);
        if tblpr.and_then(|p| p.child("tblpPr")).is_some() {
            self.unsupported.insert("floating-tables");
        }

        // (row, grid column) of each cell that starts a vertical merge.
        let mut rows: Vec<Row> = Vec::new();
        let mut header_rows = 0;
        let mut counting_headers = true;
        let mut merge_origin: Vec<Option<(usize, usize)>> = vec![None; columns.len().max(1)];
        for tr in tbl.elements().filter(|e| e.name == "tr") {
            let trpr = tr.child("trPr");
            if counting_headers && trpr.and_then(|p| p.child("tblHeader")).is_some_and(toggle) {
                header_rows += 1;
            } else {
                counting_headers = false;
            }
            if trpr.and_then(|p| p.child("gridBefore")).is_some() {
                self.unsupported.insert("uneven-rows");
            }
            let min_height = trpr
                .and_then(|p| p.child("trHeight"))
                .and_then(|h| h.attr("val"))
                .and_then(twips);
            let row_index = rows.len();
            let mut cells = Vec::new();
            let mut grid = 0;
            for tc in cells_of(tr) {
                let tcpr = tc.child("tcPr");
                let span = tcpr
                    .and_then(|p| p.child_val("gridSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                if grid >= merge_origin.len() {
                    merge_origin.resize(grid + span, None);
                }
                match tcpr.and_then(|p| p.child("vMerge")) {
                    Some(v) if v.attr("val") != Some("restart") => {
                        // Continuation: extend the origin's row span, emit nothing.
                        if let Some((r, c)) = merge_origin[grid]
                            && let Some(origin) =
                                rows.get_mut(r).and_then(|row| row.cells.get_mut(c))
                        {
                            origin.row_span += 1;
                        }
                        grid += span;
                        continue;
                    }
                    Some(_) => merge_origin[grid] = Some((row_index, cells.len())),
                    None => merge_origin[grid] = None,
                }
                let mut blocks = Vec::new();
                for child in tc.elements() {
                    self.block(child, &mut blocks);
                }
                cells.push(Cell {
                    column: grid,
                    col_span: span,
                    row_span: 1,
                    fill: tcpr
                        .and_then(|p| p.child("shd"))
                        .and_then(|s| s.attr("fill"))
                        .filter(|f| f.len() == 6 && f.chars().all(|c| c.is_ascii_hexdigit()))
                        .map(str::to_ascii_uppercase),
                    valign: match tcpr.and_then(|p| p.child_val("vAlign")) {
                        Some("center") => CellAlign::Center,
                        Some("bottom") => CellAlign::Bottom,
                        _ => CellAlign::Top,
                    },
                    borders: tcpr
                        .and_then(|p| p.child("tcBorders"))
                        .map(cell_borders)
                        .unwrap_or_default(),
                    blocks,
                });
                grid += span;
            }
            rows.push(Row { cells, min_height });
        }
        Table {
            columns,
            rows,
            header_rows,
            indent,
            borders,
            cell_padding,
            align,
        }
    }
}

/// `w:tc` of a row, looking through content controls around cells.
fn cells_of(tr: &Element) -> Vec<&Element> {
    let mut cells = Vec::new();
    for child in tr.elements() {
        match child.name.as_str() {
            "tc" => cells.push(child),
            "sdt" => {
                if let Some(content) = child.child("sdtContent") {
                    cells.extend(content.elements().filter(|e| e.name == "tc"));
                }
            }
            _ => {}
        }
    }
    cells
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
