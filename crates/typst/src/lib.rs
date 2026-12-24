//! Fast PDF path (ADR 0004): rendered DOCX → DocModel (safe subset, styles
//! resolved) → Typst source → `typst` → PDF, in process.
//!
//! Written for bloomcast, using office2pdf (Apache-2.0) as a reading reference
//! only (docs/en/notes/office2pdf.md); no code is copied from it.

mod chart;
mod drawing;
mod drawingml;
mod fonts;
mod markup;
pub mod model;
mod numbering;
mod parallel;
mod parse;
mod pictures;
pub mod sheet;
pub mod slides;
mod styles;
mod typst_gen;
mod world;
mod xml;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bloomcast_convert::{
    ConvertError, ConvertFuture, ConvertRequest, Converter, Gap, InputFormat, OutputFormat,
};
use typst_layout::PagedDocument;

pub use fonts::{FontSet, LineMetrics};

/// Backend name in `engine=` and the `X-Bloomcast-Engine` header.
pub const NAME: &str = "typst";

/// Typst memo results unused for this many compilations are dropped. Each
/// document mostly reuses only library and font work, so a short memory keeps
/// a busy server's footprint flat (a 1000-row table holds ~200 MB of layout).
const EVICT_AGE: usize = 8;

/// Workbooks printing more cells than this get an untagged PDF. Tags
/// (the structure screen readers follow) take about 50 KB a page for a
/// table of cells, so a 3,800-page sheet made a 165 MB PDF and tagging
/// took most of the export time.
const MAX_TAGGED_CELLS: usize = 20_000;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("cannot read the package: {0}")]
    Package(String),
    #[error("malformed XML in {part}: {message}")]
    Malformed { part: String, message: String },
    #[error("the document uses features outside the Typst subset: {}", .0.join(", "))]
    Unsupported(Vec<&'static str>),
    #[error("no fonts loaded")]
    NoFonts,
    #[error("typesetting failed: {0}")]
    Typeset(String),
    #[error("PDF export failed: {0}")]
    Export(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Fail with `Error::Unsupported` if anything is outside the subset.
    #[default]
    Strict,
    /// Drop or approximate what is outside the subset (for comparison/debugging).
    BestEffort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub mode: Mode,
    pub pdf_a: bool,
    /// Creation time written into the PDF, in seconds since the Unix epoch
    /// (UTC). PDF/A requires one; without it the output has no date and is
    /// byte-identical for the same input.
    pub created: Option<i64>,
    /// Threads a large workbook may be laid out on; 0 for every CPU.
    pub threads: usize,
}

/// Time spent in each phase.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Timings {
    pub parse: Duration,
    pub generate: Duration,
    pub layout: Duration,
    pub export: Duration,
}

#[derive(Debug, Clone)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub timings: Timings,
    pub unsupported: BTreeSet<&'static str>,
    pub approximations: BTreeSet<&'static str>,
    pub substitutions: BTreeSet<String>,
    /// The generated Typst source (for debugging fidelity).
    pub source: String,
}

/// Reads a DOCX into the model without typesetting (for linting and tests).
pub fn read_model(docx: &[u8]) -> Result<model::Document, Error> {
    parse::read(docx)
}

/// Features of a DOCX outside the Typst subset that show without layout:
/// those found reading it and writing the markup. Layout can still refuse
/// unequal columns that run past their page.
pub fn subset_gaps(docx: &[u8], fonts: &Arc<FontSet>) -> Result<BTreeSet<&'static str>, Error> {
    let mut document = parse::read(docx)?;
    typst_gen::fit_stories(&mut document, fonts)?;
    let mut gaps = document.unsupported.clone();
    gaps.extend(typst_gen::generate(&document, fonts).unsupported);
    Ok(gaps)
}

/// What a feature name from [`Error::Unsupported`] or [`subset_gaps`]
/// means, for template authors.
pub fn describe(feature: &str) -> &'static str {
    match feature {
        "alt-chunks" => "an embedded document (altChunk)",
        "endnotes" => "an endnote inside a footnote, with a custom mark, or missing",
        "equations" => "an equation",
        "floating-tables" => {
            "a floating table Typst cannot place (down the page, with text on both sides or by another table)"
        }
        "footnotes" => "a footnote inside a footnote, with a custom mark, or missing",
        "frames" => {
            "a frame Typst cannot place (down the page, with text on both sides or without a width)"
        }
        "images" => "a picture that cannot be read",
        "charts" => chart::DESCRIPTION,
        "shapes" => {
            "a VML group, freeform or WordArt, a linked text box, a drawing canvas or SmartArt"
        }
        "symbols" => "a symbol character (Insert → Symbol)",
        "text-wrap" => {
            "text wrapped around a picture in a table cell, header or footer, on both of its sides, or placed from the page"
        }
        "unequal-columns" => {
            "columns of unequal widths whose text flows from one column to the next"
        }
        other => sheet::describe(other)
            .or_else(|| slides::describe(other))
            .unwrap_or("a feature outside the subset"),
    }
}

/// The Typst source for a DOCX (best effort), for inspection.
pub fn typst_source(docx: &[u8], fonts: &Arc<FontSet>) -> Result<String, Error> {
    let mut document = parse::read(docx)?;
    typst_gen::fit_stories(&mut document, fonts)?;
    Ok(typst_gen::generate(&document, fonts).source)
}

pub fn convert(docx: &[u8], fonts: &Arc<FontSet>, options: Options) -> Result<Rendered, Error> {
    if fonts.is_empty() {
        return Err(Error::NoFonts);
    }
    let mut timings = Timings::default();
    let started = Instant::now();
    let mut document = parse::read(docx)?;
    timings.parse = started.elapsed();
    if options.mode == Mode::Strict && !document.unsupported.is_empty() {
        return Err(Error::Unsupported(
            document.unsupported.iter().copied().collect(),
        ));
    }

    let started = Instant::now();
    typst_gen::fit_stories(&mut document, fonts)?;
    // Measuring headers is laying out text: it counts as layout.
    let fitting = started.elapsed();
    let started = Instant::now();
    let generated = typst_gen::generate(&document, fonts);
    timings.generate = started.elapsed();
    if options.mode == Mode::Strict && !generated.unsupported.is_empty() {
        return Err(Error::Unsupported(
            generated.unsupported.iter().copied().collect(),
        ));
    }
    let mut unsupported = document.unsupported.clone();
    unsupported.extend(generated.unsupported.iter().copied());

    let started = Instant::now();
    let mut files = std::mem::take(&mut document.files);
    files.extend(generated.files);
    let paged = typeset(&generated.source, fonts, &files)?;
    timings.layout = fitting + started.elapsed();
    let mut approximations = generated.approximations;
    if has_label(&paged, typst_gen::UNBALANCED_LABEL) {
        approximations.insert("column-balance");
    }
    if has_label(&paged, typst_gen::OVERFLOW_LABEL) {
        if options.mode == Mode::Strict {
            return Err(Error::Unsupported(vec!["unequal-columns"]));
        }
        unsupported.insert("unequal-columns");
    }

    let started = Instant::now();
    let pdf = export(&paged, options, true)?;
    timings.export = started.elapsed();
    Ok(Rendered {
        pdf,
        pages: paged.pages().len(),
        timings,
        unsupported,
        approximations,
        substitutions: generated.substitutions,
        source: generated.source,
    })
}

/// Reads a rendered XLSX, computes its formulas and prints it the way
/// Excel lays out its pages (see `sheet`).
pub fn convert_xlsx(
    xlsx: &[u8],
    fonts: &Arc<FontSet>,
    options: Options,
) -> Result<Rendered, Error> {
    if fonts.is_empty() {
        return Err(Error::NoFonts);
    }
    let mut timings = Timings::default();
    let started = Instant::now();
    // `TODAY()` is the day the PDF is made: its creation time when given.
    let mut workbook = match options.created {
        Some(now) => sheet::read_at(xlsx, fonts, now)?,
        None => sheet::read(xlsx, fonts)?,
    };
    timings.parse = started.elapsed();
    // Rows are fitted to their text first, so every table's page breaks
    // are known and it is cut into pages ahead. A large workbook is laid
    // out in parts on several threads; its PDF is untagged, as tags would
    // tie the parts together.
    let tagged = sheet::printed_cells(&workbook) <= MAX_TAGGED_CELLS;
    let threads = match options.threads {
        _ if tagged => 1,
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        n => n,
    };
    // What reading found outside the subset fails strict mode before the
    // rows are measured; the rest is found while generating.
    if options.mode == Mode::Strict && !workbook.unsupported.is_empty() {
        return Err(Error::Unsupported(
            workbook.unsupported.iter().copied().collect(),
        ));
    }
    let started = Instant::now();
    sheet::fit::fit_rows(&mut workbook, fonts, threads)?;
    // Measuring rows is laying out text: it counts as layout.
    let fitting = started.elapsed();
    let started = Instant::now();
    let mut generated = sheet::generate(&workbook, fonts, true);
    timings.generate = started.elapsed();
    if options.mode == Mode::Strict && !generated.unsupported.is_empty() {
        return Err(Error::Unsupported(
            generated.unsupported.iter().copied().collect(),
        ));
    }
    let started = Instant::now();
    let paged = match sheet::parts::typeset_workbook(&generated, fonts, threads)? {
        Some(paged) => paged,
        None => {
            // A page planned ahead overflowed (rows came out taller than
            // stored): Typst breaks the tables into pages instead.
            generated = sheet::generate(&workbook, fonts, false);
            sheet::parts::typeset_workbook(&generated, fonts, threads)?
                .ok_or_else(|| Error::Typeset("pages were not planned".to_string()))?
        }
    };
    timings.layout = fitting + started.elapsed();
    let started = Instant::now();
    let pdf = export(&paged, options, tagged)?;
    timings.export = started.elapsed();
    Ok(Rendered {
        pdf,
        pages: paged.pages().len(),
        timings,
        unsupported: generated.unsupported,
        approximations: generated.approximations,
        substitutions: generated.substitutions,
        source: generated.source,
    })
}

/// Reads a rendered PPTX and prints each visible slide on a page of the
/// slide's size (see `slides`).
pub fn convert_pptx(
    pptx: &[u8],
    fonts: &Arc<FontSet>,
    options: Options,
) -> Result<Rendered, Error> {
    if fonts.is_empty() {
        return Err(Error::NoFonts);
    }
    let mut timings = Timings::default();
    let started = Instant::now();
    let deck = slides::read(pptx)?;
    timings.parse = started.elapsed();
    let started = Instant::now();
    let generated = slides::generate(&deck, fonts);
    timings.generate = started.elapsed();
    if options.mode == Mode::Strict && !generated.unsupported.is_empty() {
        return Err(Error::Unsupported(
            generated.unsupported.iter().copied().collect(),
        ));
    }
    let started = Instant::now();
    let paged = typeset(&generated.source, fonts, &generated.files)?;
    timings.layout = started.elapsed();
    let started = Instant::now();
    let pdf = export(&paged, options, true)?;
    timings.export = started.elapsed();
    Ok(Rendered {
        pdf,
        pages: paged.pages().len(),
        timings,
        unsupported: generated.unsupported,
        approximations: generated.approximations,
        substitutions: generated.substitutions,
        source: generated.source,
    })
}

/// Features of a PPTX outside what the Typst backend prints.
pub fn pptx_gaps(pptx: &[u8], fonts: &FontSet) -> Result<BTreeSet<&'static str>, Error> {
    let deck = slides::read(pptx)?;
    Ok(slides::generate(&deck, fonts).unsupported)
}

/// Features of an XLSX outside what the Typst backend prints.
pub fn xlsx_gaps(xlsx: &[u8], fonts: &FontSet) -> Result<BTreeSet<&'static str>, Error> {
    let workbook = sheet::read(xlsx, fonts)?;
    Ok(sheet::generate(&workbook, fonts, false).unsupported)
}

/// Why an XLSX's formulas are outside what the Typst backend computes: the
/// first few distinct reasons, such as `function EDATE` or `reference to
/// sheet Data`; empty when they all compute.
pub fn xlsx_formula_problems(xlsx: &[u8], fonts: &FontSet) -> Result<Vec<String>, Error> {
    Ok(sheet::read(xlsx, fonts)?.formula_problems)
}

/// Lays out Typst source.
fn typeset(
    source: &str,
    fonts: &Arc<FontSet>,
    files: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<PagedDocument, Error> {
    let world = world::DocWorld::new(source.to_string(), Arc::clone(fonts), files);
    typst::compile::<PagedDocument>(&world)
        .output
        .map_err(|errors| {
            Error::Typeset(
                errors
                    .iter()
                    .map(|e| e.message.to_string())
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })
}

/// Writes the PDF (PDF/A-2b when asked, which needs a creation time).
fn export(paged: &PagedDocument, options: Options, tagged: bool) -> Result<Vec<u8>, Error> {
    let mut pdf_options = typst_pdf::PdfOptions {
        tagged,
        ..Default::default()
    };
    if let Some(seconds) = options.created {
        pdf_options.timestamp = utc(seconds).map(typst_pdf::Timestamp::new_utc);
    }
    if options.pdf_a && pdf_options.timestamp.is_none() {
        return Err(Error::Export("PDF/A needs a creation time".to_string()));
    }
    if options.pdf_a {
        pdf_options.standards = typst_pdf::PdfStandards::new(&[typst_pdf::PdfStandard::A_2b])
            .map_err(|e| Error::Export(e.message().to_string()))?;
    }
    let pdf = typst_pdf::pdf(paged, &pdf_options).map_err(|errors| {
        Error::Export(
            errors
                .iter()
                .map(|e| e.message.to_string())
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    comemo::evict(EVICT_AGE);
    Ok(pdf)
}

/// Whether layout left a marker with this label: what only layout can
/// tell, such as unequal columns running past their page or columns that
/// could not be balanced (see `typst_gen::columns`).
fn has_label(paged: &PagedDocument, name: &str) -> bool {
    use typst::foundations::{Label, Selector};
    use typst::introspection::Introspector;
    let Some(label) = Label::new(typst::utils::PicoStr::intern(name)) else {
        return false;
    };
    !paged
        .introspector()
        .query(&Selector::Label(label))
        .is_empty()
}

/// Unix seconds → calendar date and time (UTC), proleptic Gregorian.
fn utc(seconds: i64) -> Option<typst::foundations::Datetime> {
    let days = seconds.div_euclid(86_400);
    let secs = seconds.rem_euclid(86_400);
    // Days since 1970-01-01 → civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    typst::foundations::Datetime::from_ymd_hms(
        i32::try_from(year).ok()?,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
        u8::try_from(secs / 3_600).ok()?,
        u8::try_from(secs % 3_600 / 60).ok()?,
        u8::try_from(secs % 60).ok()?,
    )
}

/// The Typst backend as a `Converter`: strict subset, runs on the blocking
/// pool, at most one conversion per CPU at a time (layout is CPU-bound and a
/// large document needs hundreds of MB while it is laid out).
#[derive(Debug, Clone)]
pub struct TypstConverter {
    fonts: Arc<FontSet>,
    running: Arc<tokio::sync::Semaphore>,
    /// Conversions allowed at once.
    limit: usize,
}

impl TypstConverter {
    pub fn new(fonts: FontSet) -> Self {
        let cpus = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self::with_concurrency(fonts, cpus)
    }

    /// At most `limit` conversions at once (at least one).
    pub fn with_concurrency(fonts: FontSet, limit: usize) -> Self {
        let limit = limit.max(1);
        Self {
            fonts: Arc::new(fonts),
            running: Arc::new(tokio::sync::Semaphore::new(limit)),
            limit,
        }
    }
}

impl Converter for TypstConverter {
    fn name(&self) -> &'static str {
        NAME
    }

    fn gaps(&self, package: &[u8]) -> Vec<Gap> {
        // A package Typst cannot read at all fails the conversion the same
        // way; the lint already reports why.
        let format = kind(package);
        let gaps = match format {
            Some(InputFormat::Xlsx) => xlsx_gaps(package, &self.fonts),
            Some(InputFormat::Pptx) => pptx_gaps(package, &self.fonts),
            _ => subset_gaps(package, &self.fonts),
        };
        let gaps = gaps.unwrap_or_default();
        let formulas = (format == Some(InputFormat::Xlsx) && gaps.contains("formulas"))
            .then(|| xlsx_formula_problems(package, &self.fonts).unwrap_or_default())
            .filter(|p| !p.is_empty())
            .map(|p| p.join("; "));
        gaps.into_iter()
            .map(|feature| Gap {
                backend: NAME,
                feature,
                description: describe(feature),
                detail: (feature == "formulas").then(|| formulas.clone()).flatten(),
                next: None,
            })
            .collect()
    }

    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_> {
        let fonts = Arc::clone(&self.fonts);
        let running = Arc::clone(&self.running);
        let limit = self.limit;
        Box::pin(async move {
            // Held by the layout itself, which runs to its end even when
            // the request waiting for it is dropped.
            let permit = Arc::clone(&running)
                .acquire_owned()
                .await
                .map_err(|e| backend_error(e.to_string()))?;
            let created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_secs()).ok());
            // The CPUs are shared between the conversions running now: a
            // large workbook alone uses them all, not each of many.
            let busy = limit - running.available_permits();
            let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
            let options = Options {
                mode: Mode::Strict,
                pdf_a: request.output == OutputFormat::PdfA2b,
                created,
                threads: (cpus / busy.max(1)).max(1),
            };
            let format = request.input;
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                match format {
                    InputFormat::Xlsx => convert_xlsx(&input, &fonts, options),
                    InputFormat::Pptx => convert_pptx(&input, &fonts, options),
                    _ => convert(&input, &fonts, options),
                }
            })
            .await
            .map_err(|e| backend_error(e.to_string()))?;
            result.map(|rendered| rendered.pdf).map_err(|e| match e {
                // Outside the subset: another backend can take it.
                Error::Unsupported(features) => ConvertError::Unsupported {
                    backend: NAME,
                    message: format!("uses {}", features.join(", ")),
                    features,
                },
                other => backend_error(other.to_string()),
            })
        })
    }
}

/// Which Office format a package is, from its main part.
fn kind(package: &[u8]) -> Option<InputFormat> {
    let read = bloomcast_ooxml::Package::read(package, &bloomcast_ooxml::Limits::default()).ok()?;
    let main = read.main_document().ok()?;
    Some(if main.ends_with("workbook.xml") {
        InputFormat::Xlsx
    } else if main.ends_with("presentation.xml") {
        InputFormat::Pptx
    } else {
        InputFormat::Docx
    })
}

fn backend_error(message: String) -> ConvertError {
    ConvertError::Backend {
        backend: NAME,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_to_utc_dates() {
        let date = |s| {
            utc(s).map(|d| {
                (
                    d.year(),
                    d.month(),
                    d.day(),
                    d.hour(),
                    d.minute(),
                    d.second(),
                )
            })
        };
        assert_eq!(
            date(0),
            Some((Some(1970), Some(1), Some(1), Some(0), Some(0), Some(0)))
        );
        // 2026-12-12 08:30:15 UTC
        assert_eq!(
            date(1_797_064_215),
            Some((Some(2026), Some(12), Some(12), Some(8), Some(30), Some(15)))
        );
        // Leap day.
        assert_eq!(
            date(951_782_400).map(|d| (d.1, d.2)),
            Some((Some(2), Some(29)))
        );
    }
}
