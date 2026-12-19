//! A long workbook laid out in parts on several threads.
//!
//! Typst lays out one document on one thread, about 5 ms a page for a
//! sheet of cells. The workbook's source can be cut where a new page starts
//! (`Generated::cuts`: each table, and each page of a long table whose rows
//! keep their heights); the parts are laid out at once and their pages put
//! back together. Page numbers in headers and footers need where each part
//! starts, known only once every part is laid out: those parts are laid out
//! a second time, numbered. A part of pages planned ahead that takes more
//! pages than planned makes the whole layout fail over (`None`), for the
//! caller to lay the tables out whole.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use typst::model::Document;
use typst_layout::PagedDocument;

use super::layout::{Cut, Generated, LAST_PAGE, PREAMBLE};
use crate::{Error, FontSet};

/// Parts per thread: more than one, so a thread left with a short part
/// takes another.
const PARTS_PER_THREAD: usize = 4;

/// Lays out a workbook's source on up to `threads` threads; `None` when a
/// page planned ahead overflowed.
pub fn typeset_workbook(
    generated: &Generated,
    fonts: &Arc<FontSet>,
    threads: usize,
) -> Result<Option<PagedDocument>, Error> {
    let parts = parts(generated, threads * PARTS_PER_THREAD);
    let sources: Vec<&str> = parts.iter().map(|p| p.source.as_ref()).collect();
    let mut docs = run(&sources, fonts, threads)?;
    let overflowed = parts
        .iter()
        .zip(&docs)
        .any(|(part, doc)| part.planned.is_some_and(|n| doc.pages().len() > n));
    if overflowed {
        return Ok(None);
    }
    if parts.len() == 1 {
        return Ok(docs.pop());
    }
    if generated.page_numbers {
        let numbered = number(&parts, &docs);
        docs = run(&numbered, fonts, threads)?;
    }
    let info = docs[0].info().clone();
    let pages = docs
        .iter()
        .flat_map(|d| d.pages().iter().cloned())
        .collect();
    Ok(Some(PagedDocument::new(pages, info)))
}

struct Part<'a> {
    /// The whole source when there is one part.
    source: Cow<'a, str>,
    /// The part sets the page number itself (a sheet's first page number).
    resets: bool,
    /// Pages planned for it, when each of its tables is planned as a page.
    planned: Option<usize>,
}

/// Pages planned for a part's cuts: one each, when all are planned.
fn planned(cuts: &[Cut]) -> Option<usize> {
    (!cuts.is_empty() && cuts.iter().all(|c| c.one_page)).then_some(cuts.len())
}

/// The source cut into at most `count` parts of similar length; one part
/// when it cannot be cut or `count` is 1.
fn parts(generated: &Generated, count: usize) -> Vec<Part<'_>> {
    let source = &generated.source;
    let cuts: &[Cut] = &generated.cuts;
    if cuts.len() < 2 || count < 2 {
        return vec![Part {
            source: Cow::Borrowed(source),
            resets: false,
            planned: planned(cuts),
        }];
    }
    let target = source.len() / count;
    let mut parts = Vec::new();
    let mut first = 0;
    while first < cuts.len() {
        let start = cuts[first].at;
        let mut last = first + 1;
        while last < cuts.len() && cuts[last].at - start < target {
            last += 1;
        }
        let end = cuts.get(last).map_or(source.len(), |c| c.at);
        let mut text = String::from(PREAMBLE);
        if let Some(setup) = &cuts[first].setup {
            text.push_str(setup);
        }
        text.push_str(&source[start..end]);
        let cuts = &cuts[first..last];
        parts.push(Part {
            source: Cow::Owned(text),
            resets: cuts.iter().any(|c| c.resets),
            planned: planned(cuts),
        });
        first = last;
    }
    parts
}

/// Each part with its first page number set and the last page's number
/// written in, from the pages each part took unnumbered.
fn number(parts: &[Part], docs: &[PagedDocument]) -> Vec<String> {
    let mut starts = Vec::with_capacity(parts.len());
    let mut next = 1;
    for (part, doc) in parts.iter().zip(docs) {
        starts.push(next);
        let pages = doc.pages();
        let last = match pages.last() {
            // A part that resets the number knows its own last number.
            Some(page) if part.resets => page.number,
            Some(_) => next + pages.len() as u64 - 1,
            None => next - 1,
        };
        next = last + 1;
    }
    let total = next - 1;
    parts
        .iter()
        .zip(starts)
        .map(|(part, start)| {
            let body = part.source.replace(LAST_PAGE, &total.to_string());
            match body.strip_prefix(PREAMBLE) {
                Some(rest) => format!("{PREAMBLE}#counter(page).update({start})\n{rest}"),
                None => body,
            }
        })
        .collect()
}

/// Lays out each source, on up to `threads` threads at once.
pub(super) fn run<S: AsRef<str> + Sync>(
    sources: &[S],
    fonts: &Arc<FontSet>,
    threads: usize,
) -> Result<Vec<PagedDocument>, Error> {
    let next = AtomicUsize::new(0);
    let files = BTreeMap::new();
    // Each thread takes the next source until none is left, and hands back
    // what it laid out with each source's index.
    let worker = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(source) = sources.get(i) else {
                return done;
            };
            done.push((i, crate::typeset(source.as_ref(), fonts, &files)));
        }
    };
    let mut laid_out: Vec<(usize, Result<PagedDocument, Error>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads.min(sources.len()))
            .map(|_| scope.spawn(worker))
            .collect();
        handles
            .into_iter()
            // A panic goes on up, as it would on one thread.
            .flat_map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    });
    // Every index was taken by exactly one thread.
    laid_out.sort_by_key(|(i, _)| *i);
    laid_out.into_iter().map(|(_, doc)| doc).collect()
}

#[cfg(test)]
mod tests {
    use typst::layout::{Frame, FrameItem};

    use super::*;

    fn fonts() -> Arc<FontSet> {
        Arc::new(FontSet::from_data(
            typst_assets::fonts().map(|data| data.to_vec()),
        ))
    }

    /// The report fixture cut into three pages by row breaks, with page
    /// numbers in the footer.
    fn workbook(first_page: Option<u32>) -> Vec<u8> {
        let xlsx = std::fs::read(format!(
            "{}/../../fixtures/spreadsheet-report/expected.xlsx",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let mut package = bloomcast_ooxml::Package::read(&xlsx, &Default::default()).unwrap();
        let name = "xl/worksheets/sheet1.xml";
        let xml = String::from_utf8(package.part(name).unwrap().to_vec()).unwrap();
        let setup = match first_page {
            Some(n) => format!(
                r#"<pageSetup paperSize="9" orientation="portrait" firstPageNumber="{n}" useFirstPageNumber="1"/>"#
            ),
            None => r#"<pageSetup paperSize="9" orientation="portrait"/>"#.to_string(),
        };
        let xml = xml
            .replace(
                r#"<pageSetup paperSize="9" orientation="portrait"/>"#,
                &format!(
                    "{setup}<headerFooter><oddFooter>&amp;CPage &amp;P of &amp;N</oddFooter></headerFooter>"
                ),
            )
            .replace(
                "</worksheet>",
                r#"<rowBreaks count="2" manualBreakCount="2"><brk id="4" max="16383" man="1"/><brk id="8" max="16383" man="1"/></rowBreaks></worksheet>"#,
            );
        package.set_part(name, xml.into_bytes()).unwrap();
        package.write().unwrap()
    }

    /// The report fixture with 400 more rows and no print area.
    fn long_workbook() -> Vec<u8> {
        let xlsx = std::fs::read(format!(
            "{}/../../fixtures/spreadsheet-report/expected.xlsx",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let rows: String = (100..500)
            .map(|r| {
                format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="C{r}"><v>2</v></c></row>"#)
            })
            .collect();
        let mut package = bloomcast_ooxml::Package::read(&xlsx, &Default::default()).unwrap();
        for (name, from, to) in [
            (
                "xl/worksheets/sheet1.xml",
                "</sheetData>".to_string(),
                format!("{rows}</sheetData>"),
            ),
            (
                "xl/workbook.xml",
                "_xlnm.Print_Area".to_string(),
                "Unused".to_string(),
            ),
        ] {
            let xml = String::from_utf8(package.part(name).unwrap().to_vec()).unwrap();
            package
                .set_part(name, xml.replace(&from, &to).into_bytes())
                .unwrap();
        }
        package.write().unwrap()
    }

    #[test]
    fn long_tables_are_planned_one_table_a_page() {
        let fonts = fonts();
        let book = crate::sheet::read(&long_workbook(), &fonts).unwrap();
        let planned = crate::sheet::generate(&book, &fonts, true);
        let tables = planned.source.matches("#table(").count();
        assert!(tables > 5, "{tables} tables");
        assert!(planned.cuts.iter().all(|c| c.one_page));
        let paged = typeset_workbook(&planned, &fonts, 2).unwrap().unwrap();
        assert_eq!(paged.pages().len(), tables);
        // Typst breaking the table itself puts the rows on the same pages,
        // and prints the one only rows 18–99 fall on, all empty, which the
        // plan leaves out as Excel does.
        let whole = crate::sheet::generate(&book, &fonts, false);
        assert_eq!(whole.source.matches("#table(").count(), 1);
        let paged_whole = typeset_workbook(&whole, &fonts, 1).unwrap().unwrap();
        assert_eq!(paged_whole.pages().len(), tables + 1);
    }

    #[test]
    fn a_planned_page_that_overflows_fails_over() {
        let fonts = fonts();
        // Two tables planned as a page each, the second three pages long.
        let table = |rows: usize| {
            format!(
                "#table(columns: (50pt,), rows: 20pt, {})\n",
                vec!["[x]"; rows].join(", ")
            )
        };
        let mut source = String::from(PREAMBLE);
        source.push_str("#set page(width: 200pt, height: 300pt, margin: 10pt)\n");
        let first = source.len();
        source.push_str(&table(10));
        let second = source.len();
        source.push_str("#pagebreak(weak: true)\n");
        source.push_str(&table(40));
        let cut = |at, setup: Option<&str>| Cut {
            at,
            setup: setup.map(str::to_string),
            resets: false,
            one_page: true,
        };
        let generated = Generated {
            source,
            substitutions: Default::default(),
            approximations: Default::default(),
            unsupported: Default::default(),
            cuts: vec![
                cut(first, None),
                cut(
                    second,
                    Some("#set page(width: 200pt, height: 300pt, margin: 10pt)\n"),
                ),
            ],
            page_numbers: false,
        };
        assert!(typeset_workbook(&generated, &fonts, 2).unwrap().is_none());
        assert!(typeset_workbook(&generated, &fonts, 1).unwrap().is_none());
    }

    #[test]
    fn a_workbook_printing_nothing_has_one_blank_page() {
        let fonts = fonts();
        let book = crate::sheet::Workbook::default();
        let generated = crate::sheet::generate(&book, &fonts, false);
        assert!(generated.cuts.is_empty());
        let paged = typeset_workbook(&generated, &fonts, 1).unwrap().unwrap();
        assert_eq!(paged.pages().len(), 1);
    }

    fn text(frame: &Frame, out: &mut String) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => text(&group.frame, out),
                FrameItem::Text(t) => out.push_str(&t.text),
                _ => {}
            }
        }
    }

    fn footers(doc: &PagedDocument) -> Vec<String> {
        doc.pages()
            .iter()
            .map(|page| {
                let mut all = String::new();
                text(&page.frame, &mut all);
                let at = all.find("Page").expect("a footer");
                all[at..].to_string()
            })
            .collect()
    }

    #[test]
    fn parts_number_pages_as_one_document_does() {
        let fonts = fonts();
        for (first, expected) in [
            (None, ["Page 1 of 3", "Page 2 of 3", "Page 3 of 3"]),
            (Some(7), ["Page 7 of 9", "Page 8 of 9", "Page 9 of 9"]),
        ] {
            let book = crate::sheet::read(&workbook(first), &fonts).unwrap();
            let generated = crate::sheet::generate(&book, &fonts, true);
            assert!(generated.page_numbers);
            assert_eq!(generated.cuts.len(), 3);
            let whole = typeset_workbook(&generated, &fonts, 1).unwrap().unwrap();
            let parts = typeset_workbook(&generated, &fonts, 2).unwrap().unwrap();
            assert_eq!(footers(&whole), expected);
            assert_eq!(footers(&parts), expected);
        }
    }

    #[test]
    fn parts_start_with_the_preamble_and_page_setup() {
        let fonts = fonts();
        let book = crate::sheet::read(&workbook(None), &fonts).unwrap();
        let generated = crate::sheet::generate(&book, &fonts, true);
        // No more parts than cuts; the whole source when one is asked for.
        assert_eq!(parts(&generated, 10).len(), 3);
        let one = parts(&generated, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].source, generated.source);
        for part in parts(&generated, 10) {
            assert!(part.source.starts_with(PREAMBLE));
            assert!(part.source.contains("#set page("), "{}", part.source);
        }
    }
}
