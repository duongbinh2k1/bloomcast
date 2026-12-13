//! Compile and render times on the golden fixtures.
//!
//!   cargo bench -p bloomcast-core --bench render
//!   cargo bench -p bloomcast-core --bench render -- --save-baseline main
//!   cargo bench -p bloomcast-core --bench render -- --baseline main
//!
//! Throughput is counted in documents, so criterion prints documents per
//! second next to the time per document.

use std::path::{Path, PathBuf};

use bloomcast_core::{Engine, Options};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};

/// One fixture of each kind, plus the 1,000-row table as the large case.
const CASES: &[&str] = &[
    "invoice-basic",
    "formatters-vi",
    "nested-loops-conditions",
    "rich-text",
    "qr-barcode",
    "large-table",
    "spreadsheet-report",
    "presentation-slides",
];

fn fixture(case: &str) -> (Vec<u8>, serde_json::Value) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(case);
    let template = ["docx", "xlsx", "pptx"]
        .iter()
        .map(|ext| dir.join(format!("template.{ext}")))
        .find(|path| path.exists())
        .unwrap_or_else(|| panic!("{case} has no template"));
    let data = std::fs::read(dir.join("data.json")).expect("data.json");
    (
        read(&template),
        serde_json::from_slice(&data).expect("data.json is JSON"),
    )
}

fn read(path: &PathBuf) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn compile(c: &mut Criterion) {
    let engine = Engine::new(Options::default());
    let mut group = c.benchmark_group("compile");
    group.throughput(Throughput::Elements(1));
    for case in CASES {
        let (template, _) = fixture(case);
        group.bench_function(*case, |b| b.iter(|| engine.compile(&template).unwrap()));
    }
    group.finish();
}

fn render(c: &mut Criterion) {
    let engine = Engine::new(Options::default());
    let mut group = c.benchmark_group("render");
    group.throughput(Throughput::Elements(1));
    for case in CASES {
        let (template, data) = fixture(case);
        let compiled = engine.compile(&template).unwrap();
        group.bench_function(*case, |b| {
            b.iter(|| engine.render(&compiled, &data).unwrap())
        });
    }
    group.finish();
}

criterion_group!(benches, compile, render);
criterion_main!(benches);
