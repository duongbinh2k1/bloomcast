//! DOCX → PDF through Typst, on rendered golden fixtures.
//!
//!   cargo bench -p bloomcast-typst --bench pdf
//!
//! Fonts come from `typst-assets`, so timings do not depend on the machine's
//! fonts. Compare with LibreOffice through the server (`docs/en/testing.md`
//! §Performance).

use std::path::Path;
use std::sync::Arc;

use bloomcast_typst::{FontSet, Mode, Options, convert};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};

const CASES: &[&str] = &[
    "invoice-basic",
    "formatters-vi",
    "nested-loops-conditions",
    "rich-text",
    "images",
    "large-table",
];

fn rendered(case: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(case)
        .join("expected.docx");
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn pdf(c: &mut Criterion) {
    let fonts = Arc::new(FontSet::from_data(
        typst_assets::fonts().map(<[u8]>::to_vec),
    ));
    let options = Options {
        mode: Mode::BestEffort,
        ..Options::default()
    };
    let mut group = c.benchmark_group("pdf");
    group.throughput(Throughput::Elements(1));
    group.sample_size(20);
    for case in CASES {
        let docx = rendered(case);
        group.bench_function(*case, |b| {
            b.iter(|| convert(&docx, &fonts, options).unwrap());
        });
    }
    group.finish();
}

criterion_group!(benches, pdf);
criterion_main!(benches);
