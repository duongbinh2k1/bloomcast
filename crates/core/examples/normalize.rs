//! Dev tool: `cargo run -p bloomcast-core --example normalize -- file.docx [--out normalized.docx]`
//! Normalizes runs in the document, headers and footers, parses every tag, prints
//! the tags (canonical form) and diagnostics, and optionally writes the normalized package.

use std::process::ExitCode;

use bloomcast_core::normalize::{Delimiters, SpanKind, normalize_package};
use bloomcast_core::ooxml::{Limits, Package};
use bloomcast_core::syntax::{BUILTIN_FORMATTERS, parse_part};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let inputs = args.iter().take_while(|a| *a != "--out");
    let mut failed = false;
    for path in inputs {
        if let Err(message) = run(path, out.as_deref()) {
            eprintln!("{path}: {message}");
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run(path: &str, out: Option<&str>) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut package = Package::read(&bytes, &Limits::default()).map_err(|e| e.to_string())?;
    let parts = normalize_package(&package, &Delimiters::default())
        .map_err(|e| format!("{} {e}", e.code()))?;
    println!("{path}");
    for part in parts {
        let original = package.part(&part.part).map_or(0, <[u8]>::len);
        let tags = part
            .spans
            .iter()
            .filter(|s| s.kind == SpanKind::Tag)
            .count();
        println!(
            "  {}: {tags} tags, {} escapes, {} bytes -> {} bytes",
            part.part,
            part.spans.len() - tags,
            original,
            part.xml.len()
        );
        let parsed = parse_part(&part, &Delimiters::default(), BUILTIN_FORMATTERS);
        for tag in &parsed.tags {
            println!(
                "    {}  =>  {}  (paragraph {})",
                tag.text, tag.tag, tag.location.paragraph
            );
        }
        for diagnostic in part.diagnostics.iter().chain(&parsed.diagnostics) {
            println!("    ! {diagnostic}");
        }
        package
            .set_part(&part.part, part.xml)
            .map_err(|e| e.to_string())?;
    }
    if let Some(out) = out {
        std::fs::write(out, package.write().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
