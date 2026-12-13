//! Dev tool: `cargo run -p bloomcast-ooxml --example inspect -- file.docx [more.docx…]`
//! Prints the parts and main document of each package and checks that a
//! read → write round trip keeps every part byte-identical.

use std::process::ExitCode;

use bloomcast_ooxml::{Limits, Package};

fn main() -> ExitCode {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        if let Err(message) = inspect(&path) {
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

fn inspect(path: &str) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let package =
        Package::read(&bytes, &Limits::default()).map_err(|e| format!("{} {e}", e.code()))?;
    let main = package.main_document().map_err(|e| e.to_string())?;
    let types = package.content_types().map_err(|e| e.to_string())?;
    println!("{path}: main document {main}");
    for name in package.part_names() {
        let size = package.part(name).map_or(0, <[u8]>::len);
        println!("  {size:>9}  {name}  [{}]", types.of(name).unwrap_or("?"));
    }
    for rel in package.relationships_of(&main).map_err(|e| e.to_string())? {
        println!("  rel {} -> {} ({:?})", rel.id, rel.target, rel.mode);
    }

    let written = package.write().map_err(|e| e.to_string())?;
    let reread = Package::read(&written, &Limits::default()).map_err(|e| e.to_string())?;
    // Order may differ only because [Content_Types].xml is always written first.
    let same = package.part_names().count() == reread.part_names().count()
        && package
            .part_names()
            .all(|n| package.part(n) == reread.part(n));
    println!(
        "  round trip: {}",
        if same { "identical parts" } else { "MISMATCH" }
    );
    if same {
        Ok(())
    } else {
        Err("round trip changed parts".into())
    }
}
