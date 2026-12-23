//! `cargo run --release -p bloomcast-typst --example topdf -- in.docx|in.xlsx|in.pptx out.pdf --fonts DIR [--best-effort] [--typ out.typ] [--repeat N]`
//! Converts a DOCX with the Typst backend and prints the time of each phase.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use bloomcast_typst::{FontSet, Mode, Options, convert};

/// The server's allocator, so timings match it (the system allocator
/// serialises threads on macOS).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let (Some(input), Some(output), Some(fonts)) = (args.first(), args.get(1), flag("--fonts"))
    else {
        eprintln!(
            "usage: topdf in.docx|in.xlsx|in.pptx out.pdf --fonts DIR [--best-effort] [--typ out.typ] [--repeat N]"
        );
        std::process::exit(2);
    };
    let started = Instant::now();
    let fonts = Arc::new(FontSet::from_dir(&PathBuf::from(fonts)).expect("font folder"));
    eprintln!("fonts loaded in {:?}", started.elapsed());
    let docx = std::fs::read(input).expect("input");
    let options = Options {
        mode: if args.iter().any(|a| a == "--best-effort") {
            Mode::BestEffort
        } else {
            Mode::Strict
        },
        pdf_a: args.iter().any(|a| a == "--pdfa"),
        created: args.iter().any(|a| a == "--pdfa").then_some(1_797_064_215),
        threads: flag("--threads").and_then(|n| n.parse().ok()).unwrap_or(0),
    };
    let repeat: usize = flag("--repeat").and_then(|n| n.parse().ok()).unwrap_or(1);
    let mut last = None;
    let started = Instant::now();
    for _ in 0..repeat {
        let result = if input.ends_with(".xlsx") {
            bloomcast_typst::convert_xlsx(&docx, &fonts, options)
        } else if input.ends_with(".pptx") {
            bloomcast_typst::convert_pptx(&docx, &fonts, options)
        } else {
            convert(&docx, &fonts, options)
        };
        match result {
            Ok(rendered) => last = Some(rendered),
            Err(error) => {
                eprintln!("error: {error}");
                if input.ends_with(".xlsx")
                    && let Ok(problems) = bloomcast_typst::xlsx_formula_problems(&docx, &fonts)
                {
                    for problem in problems {
                        eprintln!("  formula: {problem}");
                    }
                }
                // The markup Typst refused, to see why.
                if let Some(typ) = flag("--typ")
                    && let Ok(source) = bloomcast_typst::typst_source(&docx, &fonts)
                {
                    std::fs::write(typ, source).expect("write typ");
                }
                std::process::exit(1);
            }
        }
    }
    let total = started.elapsed();
    let rendered = last.expect("at least one run");
    std::fs::write(output, &rendered.pdf).expect("write pdf");
    if let Some(typ) = flag("--typ") {
        std::fs::write(typ, &rendered.source).expect("write typ");
    }
    let t = rendered.timings;
    println!(
        "{} pages, {} bytes; last run: parse {:?}, generate {:?}, layout {:?}, export {:?}; average of {repeat}: {:?}",
        rendered.pages,
        rendered.pdf.len(),
        t.parse,
        t.generate,
        t.layout,
        t.export,
        total / repeat as u32
    );
    for (label, set) in [
        (
            "unsupported",
            rendered
                .unsupported
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        ),
        (
            "approximated",
            rendered
                .approximations
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        ("fonts", rendered.substitutions.iter().cloned().collect()),
    ] {
        if !set.is_empty() {
            println!("{label}: {}", set.join(", "));
        }
    }
}
