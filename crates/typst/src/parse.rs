//! DOCX → DocModel. Reads the parts through `docgen-ooxml` (shared with core),
//! resolves styles, and records every feature outside the safe subset in
//! `Document::unsupported` instead of failing.

use std::collections::BTreeSet;

use docgen_ooxml::{Limits, Package};
use unicode_normalization::UnicodeNormalization;

use crate::Error;
use crate::model::{
    Align, Block, Cell, CellAlign, Document, Inline, PageSetup, Paragraph, ParagraphProps, Row,
    RunProps, Table,
};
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
    Ok(Reader::new(&sheet).document(&document))
}

fn parse_part(package: &Package, name: &str) -> Result<Option<Element>, Error> {
    package
        .part(name)
        .map(|bytes| xml::parse(name, bytes))
        .transpose()
}

struct Reader<'a> {
    sheet: &'a StyleSheet,
    unsupported: BTreeSet<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(sheet: &'a StyleSheet) -> Self {
        Self {
            sheet,
            unsupported: BTreeSet::new(),
        }
    }

    fn document(mut self, document: &Element) -> Document {
        let mut blocks = Vec::new();
        let mut page = PageSetup::default();
        if let Some(body) = document.child("body") {
            for child in body.elements() {
                if child.name == "sectPr" {
                    page = self.section(child);
                } else {
                    self.block(child, &mut blocks);
                }
            }
        }
        Document {
            page,
            blocks,
            unsupported: self.unsupported,
        }
    }

    fn section(&mut self, sect: &Element) -> PageSetup {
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
        }
        for child in sect.elements() {
            match child.name.as_str() {
                "headerReference" | "footerReference" => {
                    self.unsupported.insert("headers-footers");
                }
                "cols" if child.attr("num").and_then(|n| n.parse::<u32>().ok()) > Some(1) => {
                    self.unsupported.insert("columns");
                }
                _ => {}
            }
        }
        page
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
        let props = ppr.map_or(style_paragraph.clone(), |ppr| {
            style_paragraph.overlay(&paragraph_props(ppr))
        });
        if let Some(ppr) = ppr {
            if ppr.child("numPr").is_some() {
                self.unsupported.insert("numbering");
            }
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
        let mut current = Paragraph {
            props: props.clone(),
            mark,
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
                "hyperlink" | "ins" | "smartTag" | "customXml" | "fldSimple" | "dir" | "bdo" => {
                    if child.name == "fldSimple" {
                        self.unsupported.insert("fields");
                    }
                    self.inlines(child, base, current, out);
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
        for child in r.elements() {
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
                "drawing" => {
                    self.unsupported.insert("images");
                }
                "pict" | "object" => {
                    self.unsupported.insert("shapes");
                }
                "footnoteReference" | "endnoteReference" => {
                    self.unsupported.insert("footnotes");
                }
                "fldChar" | "instrText" => {
                    self.unsupported.insert("fields");
                }
                _ => {}
            }
        }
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
