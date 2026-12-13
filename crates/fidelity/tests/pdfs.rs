//! Rasterizing and scoring real PDFs from the Typst backend.

use std::process::Command;
use std::sync::Arc;

use bloomcast_fidelity::{compare, rasterize};
use bloomcast_typst::{FontSet, Options, convert};

const DPI: f32 = 50.0;

fn pdf(case: &str) -> Vec<u8> {
    let fonts = Arc::new(FontSet::from_data(
        typst_assets::fonts().map(|data| data.to_vec()),
    ));
    let docx = std::fs::read(format!(
        "{}/../../fixtures/{case}/expected.docx",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    convert(&docx, &fonts, Options::default()).unwrap().pdf
}

#[test]
fn a_pdf_matches_itself_and_not_another_document() {
    let letters = rasterize(&pdf("page-breaks"), DPI).unwrap();
    assert_eq!(letters.len(), 4);
    // A4 at 50 dpi.
    assert_eq!((letters[0].width, letters[0].height), (413, 584));
    assert!(letters[0].gray.iter().any(|&g| g < 100), "no ink rendered");
    let same = compare(&letters, &letters, DPI);
    assert!((same.layout - 1.0).abs() < 1e-9 && (same.ssim - 1.0).abs() < 1e-9);

    let invoice = rasterize(&pdf("invoice-basic"), DPI).unwrap();
    let other = compare(&letters, &invoice, DPI);
    assert_eq!((other.reference_pages, other.candidate_pages), (4, 1));
    assert!(other.layout < 0.5 && other.worst == 0.0, "{other:?}");
}

#[test]
fn compare_command_prints_scores_and_writes_diffs() {
    let dir = std::env::temp_dir().join(format!("bloomcast-fidelity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.pdf"), dir.join("b.pdf"));
    std::fs::write(&a, pdf("sub-templates")).unwrap();
    std::fs::write(&b, pdf("table-vertical-merge")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bloomcast-fidelity"))
        .args([
            "compare",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--diffs",
        ])
        .arg(dir.join("diffs"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.starts_with("pages 1 vs 1; layout "), "{text}");
    assert!(dir.join("diffs/page-1.png").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}
