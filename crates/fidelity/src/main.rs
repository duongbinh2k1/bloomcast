//! `bloomcast-fidelity`: visual comparison of PDFs (`docs/08-testing-fidelity.md`).
//!
//! - `compare REF.pdf CANDIDATE.pdf` scores one PDF against another (for
//!   example a Word PDF of a private template against bloomcast's).
//! - `report` converts every fixture's `expected.docx` with each backend and
//!   scores it against `reference-word.pdf` when the fixture has one, else
//!   Typst against LibreOffice; writes `report.md`, `report.json`, the PDFs
//!   and diff images. `--check` fails when a backend scores below the
//!   fixture's `visual_min_layout` against its Word reference.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use bloomcast_convert::{ConvertRequest, Converter, Gotenberg, InputFormat, OutputFormat};
use bloomcast_fidelity::{Score, compare, diff_png, rasterize};
use bloomcast_typst::{FontSet, Mode, Options};
use clap::{Parser, Subcommand};
use serde::Serialize;

#[derive(Parser)]
#[command(name = "bloomcast-fidelity", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Score a candidate PDF against a reference PDF.
    Compare {
        reference: PathBuf,
        candidate: PathBuf,
        /// Resolution pages are compared at.
        #[arg(long, default_value_t = 50.0)]
        dpi: f32,
        /// Write one diff image per page here (red: only in the reference,
        /// blue: only in the candidate).
        #[arg(long)]
        diffs: Option<PathBuf>,
    },
    /// Convert every fixture with each backend and score the PDFs.
    Report {
        #[arg(long, default_value = "fixtures")]
        fixtures: PathBuf,
        /// Fonts for the Typst backend.
        #[arg(long)]
        fonts: PathBuf,
        /// Gotenberg for the LibreOffice backend (skipped without it).
        #[arg(long)]
        gotenberg: Option<String>,
        #[arg(long, default_value = "target/fidelity")]
        out: PathBuf,
        #[arg(long, default_value_t = 50.0)]
        dpi: f32,
        /// Fail when a backend scores below a fixture's `visual_min_layout`
        /// against its `reference-word.pdf`.
        #[arg(long)]
        check: bool,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Compare {
            reference,
            candidate,
            dpi,
            diffs,
        } => compare_files(&reference, &candidate, dpi, diffs.as_deref()),
        Command::Report {
            fixtures,
            fonts,
            gotenberg,
            out,
            dpi,
            check,
        } => report(&fixtures, &fonts, gotenberg.as_deref(), &out, dpi, check),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Scores `candidate` against `reference`, writing diff images to `diffs`.
fn score_pdfs(
    reference: &[u8],
    candidate: &[u8],
    dpi: f32,
    diffs: Option<&Path>,
) -> Result<Score, String> {
    let (a, b) = (rasterize(reference, dpi)?, rasterize(candidate, dpi)?);
    if let Some(dir) = diffs {
        for (i, (p, q)) in a.iter().zip(&b).enumerate() {
            write(&dir.join(format!("page-{}.png", i + 1)), &diff_png(p, q)?)?;
        }
    }
    Ok(compare(&a, &b, dpi))
}

fn compare_files(
    reference: &Path,
    candidate: &Path,
    dpi: f32,
    diffs: Option<&Path>,
) -> Result<bool, String> {
    let score = score_pdfs(&read(reference)?, &read(candidate)?, dpi, diffs)?;
    println!(
        "pages {} vs {}; layout {:.3} (worst page {:.3}), ssim {:.3}",
        score.reference_pages, score.candidate_pages, score.layout, score.worst, score.ssim
    );
    for (i, page) in score.pages.iter().enumerate() {
        println!(
            "  page {}: layout {:.3}, ssim {:.3}, ink differing {:.1}%",
            i + 1,
            page.layout,
            page.ssim,
            page.ink_diff * 100.0
        );
    }
    Ok(true)
}

#[derive(Serialize)]
struct Row {
    case: String,
    backend: &'static str,
    /// `word` or the backend used as reference.
    reference: &'static str,
    /// `None` when the backend made no PDF (`note` says why).
    score: Option<Score>,
    note: String,
    /// Below the fixture's threshold (only checked against Word).
    failed: bool,
}

/// `visual_min_layout = 0.85` in `meta.toml`.
fn threshold(meta: &str) -> Option<f64> {
    meta.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == "visual_min_layout")
        .and_then(|(_, value)| value.trim().parse().ok())
}

/// A backend's PDF (or why it made none) and a note about it.
type Made = (&'static str, Result<Vec<u8>, String>, String);

struct Backends {
    fonts: Arc<FontSet>,
    gotenberg: Option<Gotenberg>,
    runtime: tokio::runtime::Runtime,
}

impl Backends {
    /// `(pdf, note)`: Typst strict, else best effort with a note.
    fn typst(&self, docx: &[u8]) -> Result<(Vec<u8>, String), String> {
        let strict = Options {
            mode: Mode::Strict,
            ..Options::default()
        };
        match bloomcast_typst::convert(docx, &self.fonts, strict) {
            Ok(rendered) => Ok((rendered.pdf, String::new())),
            Err(bloomcast_typst::Error::Unsupported(features)) => {
                let best = Options {
                    mode: Mode::BestEffort,
                    ..Options::default()
                };
                let rendered =
                    bloomcast_typst::convert(docx, &self.fonts, best).map_err(|e| e.to_string())?;
                Ok((
                    rendered.pdf,
                    format!("outside the subset ({}); best effort", features.join(", ")),
                ))
            }
            Err(e) => Err(e.to_string()),
        }
    }

    fn libreoffice(&self, docx: &[u8]) -> Option<Result<Vec<u8>, String>> {
        let gotenberg = self.gotenberg.as_ref()?;
        let request = ConvertRequest {
            input: InputFormat::Docx,
            output: OutputFormat::Pdf,
        };
        Some(
            self.runtime
                .block_on(gotenberg.convert(docx.to_vec(), request))
                .map_err(|e| e.to_string()),
        )
    }
}

fn report(
    fixtures: &Path,
    fonts: &Path,
    gotenberg: Option<&str>,
    out: &Path,
    dpi: f32,
    check: bool,
) -> Result<bool, String> {
    let backends = Backends {
        fonts: Arc::new(FontSet::from_dir(fonts).map_err(|e| format!("{}: {e}", fonts.display()))?),
        gotenberg: gotenberg
            .map(|url| Gotenberg::new(url, Duration::from_secs(120)))
            .transpose()
            .map_err(|e| e.to_string())?,
        runtime: tokio::runtime::Runtime::new().map_err(|e| e.to_string())?,
    };
    let mut cases: Vec<PathBuf> = std::fs::read_dir(fixtures)
        .map_err(|e| format!("{}: {e}", fixtures.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|dir| dir.join("expected.docx").is_file())
        .collect();
    cases.sort();
    let mut rows = Vec::new();
    for dir in &cases {
        let case = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        eprintln!("{case}");
        rows.extend(report_case(&backends, dir, &case, &out.join(&case), dpi)?);
    }
    write(&out.join("report.md"), markdown(&rows, dpi).as_bytes())?;
    let json = serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?;
    write(&out.join("report.json"), json.as_bytes())?;
    println!("{}", markdown(&rows, dpi));
    eprintln!("report: {}", out.join("report.md").display());
    Ok(!check || rows.iter().all(|r| !r.failed))
}

fn report_case(
    backends: &Backends,
    dir: &Path,
    case: &str,
    out: &Path,
    dpi: f32,
) -> Result<Vec<Row>, String> {
    let docx = read(&dir.join("expected.docx"))?;
    let meta = std::fs::read_to_string(dir.join("meta.toml")).unwrap_or_default();
    let word = std::fs::read(dir.join("reference-word.pdf")).ok();
    let mut pdfs: Vec<Made> = Vec::new();
    match backends.typst(&docx) {
        Ok((pdf, note)) => pdfs.push(("typst", Ok(pdf), note)),
        Err(e) => pdfs.push(("typst", Err(e), String::new())),
    }
    if let Some(result) = backends.libreoffice(&docx) {
        pdfs.push(("libreoffice", result, String::new()));
    }
    for (backend, pdf, _) in &pdfs {
        if let Ok(pdf) = pdf {
            write(&out.join(format!("{backend}.pdf")), pdf)?;
        }
    }
    let lo = pdfs
        .iter()
        .find(|(b, _, _)| *b == "libreoffice")
        .and_then(|(_, pdf, _)| pdf.as_ref().ok().cloned());
    let (reference, against): (Option<Vec<u8>>, &'static str) = match (word, lo) {
        (Some(word), _) => (Some(word), "word"),
        (None, Some(lo)) => (Some(lo), "libreoffice"),
        (None, None) => (None, "none"),
    };
    let limit = threshold(&meta);
    let mut rows = Vec::new();
    for (backend, pdf, note) in pdfs {
        if backend == against {
            continue;
        }
        let row = |score: Option<Score>, note: String| {
            let failed = against == "word"
                && limit.is_some_and(|min| score.as_ref().is_none_or(|s| s.layout < min));
            Row {
                case: case.to_string(),
                backend,
                reference: against,
                score,
                note,
                failed,
            }
        };
        rows.push(match (pdf, &reference) {
            (Err(e), _) => row(None, e),
            (Ok(_), None) => row(None, "no reference (no Word PDF, no LibreOffice)".into()),
            (Ok(pdf), Some(reference)) => {
                let diffs = out.join(format!("diff-{backend}"));
                let score = score_pdfs(reference, &pdf, dpi, Some(&diffs))?;
                row(Some(score), note)
            }
        });
    }
    Ok(rows)
}

fn markdown(rows: &[Row], dpi: f32) -> String {
    let mut out = "| Case | Backend | Against | Pages | Layout | Worst page | SSIM | Ink differing | Note |\n|---|---|---|---|---|---|---|---|---|\n"
        .to_string();
    for row in rows {
        let cells = match &row.score {
            Some(s) => {
                let ink =
                    s.pages.iter().map(|p| p.ink_diff).sum::<f64>() / s.pages.len().max(1) as f64;
                format!(
                    "{} / {} | {:.3} | {:.3} | {:.3} | {:.1}%",
                    s.candidate_pages,
                    s.reference_pages,
                    s.layout,
                    s.worst,
                    s.ssim,
                    ink * 100.0
                )
            }
            None => "— | — | — | — | —".to_string(),
        };
        let mark = if row.failed {
            " **below threshold**"
        } else {
            ""
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {}{mark} |\n",
            row.case, row.backend, row.reference, cells, row.note
        ));
    }
    out.push_str(&format!(
        "\nPages compared at {dpi} dpi, ink only (pixels darker than {}). Layout: SSIM of ink density in ~3 mm cells (same lines in the same places score high in another font). SSIM: pixel level (another font scores low). 1 = identical; a missing page scores 0.\n",
        bloomcast_fidelity::INK
    ));
    out
}
