//! Streaming walk over a WordprocessingML part, collecting for each paragraph
//! its runs, text nodes and non-text run content, with byte ranges.

use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{CoreError, TableCell};

/// One `<w:r>` of a paragraph.
#[derive(Debug)]
pub(super) struct Run {
    pub range: Range<usize>,
    pub rpr: Option<Range<usize>>,
    /// Has content other than `<w:rPr>` and `<w:t>` (tab, drawing, field char…).
    pub has_other: bool,
}

/// A non-empty `<w:t>` element.
#[derive(Debug)]
pub(super) struct TextNode {
    pub run: usize,
    pub start_tag: Range<usize>,
    pub content: Range<usize>,
    pub preserve: bool,
}

#[derive(Debug)]
pub(super) enum Item {
    Text(TextNode),
    /// Run content that is not plain text; a tag must not span it.
    Barrier,
}

/// A paragraph with the content that belongs to it directly
/// (text of nested paragraphs, e.g. in text boxes, belongs to those).
#[derive(Debug)]
pub(super) struct Paragraph {
    pub ordinal: usize,
    pub table: Option<TableCell>,
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    /// `<w:proofErr>` ranges with the number of items before them.
    pub proof_errors: Vec<(Range<usize>, usize)>,
}

/// Run children that carry no visible text of their own and never split a tag.
const IGNORED_RUN_CHILDREN: &[&str] = &[
    "delText",
    "instrText",
    "delInstrText",
    "lastRenderedPageBreak",
];

#[derive(Debug)]
enum Frame {
    Paragraph,
    Run(usize),
    RunProperties(usize, usize),
    Text {
        run: usize,
        start_tag: Range<usize>,
        preserve: bool,
    },
    Table,
    Row,
    Cell,
    Other,
}

struct Walker<'a> {
    xml: &'a [u8],
    stack: Vec<Frame>,
    open: Vec<Paragraph>,
    done: Vec<Paragraph>,
    tables: Vec<TableCell>,
    paragraph_count: usize,
    table_count: usize,
}

/// Collects all paragraphs of a part, in order of their closing tags.
pub(super) fn paragraphs(part: &str, xml: &[u8]) -> Result<Vec<Paragraph>, CoreError> {
    let mut reader = Reader::from_reader(xml);
    let mut walker = Walker {
        xml,
        stack: Vec::new(),
        open: Vec::new(),
        done: Vec::new(),
        tables: Vec::new(),
        paragraph_count: 0,
        table_count: 0,
    };
    loop {
        let before = position(&reader);
        let event = reader.read_event().map_err(|e| CoreError::xml(part, e))?;
        let after = position(&reader);
        match event {
            Event::Start(e) => walker.open(&e, before..after),
            Event::Empty(e) => {
                walker.open(&e, before..after);
                walker.close(before, after);
            }
            Event::End(_) => walker.close(before, after),
            Event::DocType(_) => return Err(CoreError::xml(part, "DOCTYPE is not allowed")),
            Event::Eof => break,
            _ => {}
        }
    }
    if !walker.stack.is_empty() {
        return Err(CoreError::xml(part, "unexpected end of document"));
    }
    Ok(walker.done)
}

fn position(reader: &Reader<&[u8]>) -> usize {
    usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
}

impl Walker<'_> {
    fn open(&mut self, e: &BytesStart<'_>, tag: Range<usize>) {
        let name = e.local_name().into_inner().to_string();
        let frame = match self.stack.last() {
            Some(Frame::Run(run)) => self.open_run_child(*run, &name, e, tag),
            _ => self.open_structure(&name, tag),
        };
        self.stack.push(frame);
    }

    fn open_run_child(
        &mut self,
        run: usize,
        name: &str,
        e: &BytesStart<'_>,
        tag: Range<usize>,
    ) -> Frame {
        match name {
            "rPr" => Frame::RunProperties(run, tag.start),
            "t" => {
                let preserve = e
                    .attributes()
                    .flatten()
                    .any(|a| a.key.local_name().into_inner() == "space" && a.value == "preserve");
                Frame::Text {
                    run,
                    start_tag: tag,
                    preserve,
                }
            }
            _ if IGNORED_RUN_CHILDREN.contains(&name) => Frame::Other,
            _ => {
                if let Some(paragraph) = self.open.last_mut() {
                    paragraph.items.push(Item::Barrier);
                    paragraph.runs[run].has_other = true;
                }
                Frame::Other
            }
        }
    }

    fn open_structure(&mut self, name: &str, tag: Range<usize>) -> Frame {
        match name {
            "p" => {
                self.paragraph_count += 1;
                self.open.push(Paragraph {
                    ordinal: self.paragraph_count,
                    table: self.tables.last().copied(),
                    runs: Vec::new(),
                    items: Vec::new(),
                    proof_errors: Vec::new(),
                });
                Frame::Paragraph
            }
            "r" => match self.open.last_mut() {
                Some(paragraph) => {
                    paragraph.runs.push(Run {
                        range: tag,
                        rpr: None,
                        has_other: false,
                    });
                    Frame::Run(paragraph.runs.len() - 1)
                }
                None => Frame::Other,
            },
            "proofErr" => {
                if let Some(paragraph) = self.open.last_mut() {
                    let items = paragraph.items.len();
                    paragraph.proof_errors.push((tag, items));
                }
                Frame::Other
            }
            "tbl" => {
                self.table_count += 1;
                self.tables.push(TableCell {
                    table: self.table_count,
                    row: 0,
                    cell: 0,
                });
                Frame::Table
            }
            "tr" => {
                if let Some(table) = self.tables.last_mut() {
                    table.row += 1;
                    table.cell = 0;
                }
                Frame::Row
            }
            "tc" => {
                if let Some(table) = self.tables.last_mut() {
                    table.cell += 1;
                }
                Frame::Cell
            }
            _ => Frame::Other,
        }
    }

    /// `before..after` is the closing tag (or the whole empty element).
    fn close(&mut self, before: usize, after: usize) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        match frame {
            Frame::Paragraph => {
                if let Some(paragraph) = self.open.pop() {
                    self.done.push(paragraph);
                }
            }
            Frame::Table => {
                self.tables.pop();
            }
            Frame::Run(run) => {
                if let Some(paragraph) = self.open.last_mut() {
                    paragraph.runs[run].range.end = after;
                }
            }
            Frame::RunProperties(run, start) => {
                if let Some(paragraph) = self.open.last_mut() {
                    paragraph.runs[run].rpr = Some(start..after);
                }
            }
            Frame::Text {
                run,
                start_tag,
                preserve,
            } => {
                let Some(paragraph) = self.open.last_mut() else {
                    return;
                };
                if start_tag.end == after {
                    return; // `<w:t/>`: no text
                }
                let content = start_tag.end..before;
                if self.xml[content.clone()].contains(&b'<') {
                    // Comments/CDATA inside text: never put a tag there.
                    paragraph.items.push(Item::Barrier);
                    paragraph.runs[run].has_other = true;
                } else if !content.is_empty() {
                    paragraph.items.push(Item::Text(TextNode {
                        run,
                        start_tag,
                        content,
                        preserve,
                    }));
                }
            }
            Frame::Row | Frame::Cell | Frame::Other => {}
        }
    }
}
