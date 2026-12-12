//! Golden fixtures (`fixtures/<case>/`, `docs/08-testing-fidelity.md`): render
//! `template.docx` with `data.json` and compare every part with `expected.docx`.
//! `UPDATE_GOLDEN=1 cargo test -p docgen-core --test fixtures` rewrites the
//! goldens; review the diff by hand before committing.

use std::path::{Path, PathBuf};

use docgen_core::ooxml::{Limits, Package};
use docgen_core::{Engine, Options};

fn fixture_dirs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("template.docx").is_file())
        .collect();
    dirs.sort();
    dirs
}

/// Value of a `key = true|false` line of `meta.toml`, or `default`.
fn flag(meta: &str, key: &str, default: bool) -> bool {
    meta.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map_or(default, |(_, v)| v.trim() == "true")
}

fn render(dir: &Path) -> Vec<u8> {
    let meta = std::fs::read_to_string(dir.join("meta.toml")).unwrap_or_default();
    let defaults = Options::default();
    let options = Options {
        strict: flag(&meta, "strict", defaults.strict),
        strip_comments: flag(&meta, "strip_comments", defaults.strip_comments),
        ..defaults
    };
    let engine = Engine::new(options);
    let template = std::fs::read(dir.join("template.docx")).unwrap();
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("data.json")).unwrap()).unwrap();
    let compiled = engine
        .compile(&template)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let rendered = engine
        .render(&compiled, &data)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    assert!(
        rendered.diagnostics.is_empty(),
        "{}: {:?}",
        dir.display(),
        rendered.diagnostics
    );
    rendered.docx
}

fn well_formed(xml: &[u8]) -> Result<(), String> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    reader.config_mut().check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// First difference with some context, for a readable failure.
fn first_difference(expected: &[u8], actual: &[u8]) -> String {
    let at = expected
        .iter()
        .zip(actual)
        .position(|(a, b)| a != b)
        .unwrap_or(expected.len().min(actual.len()));
    let window = |bytes: &[u8]| {
        let start = at.saturating_sub(80);
        String::from_utf8_lossy(&bytes[start..(at + 80).min(bytes.len())]).into_owned()
    };
    format!(
        "at byte {at}\nexpected: …{}…\n  actual: …{}…",
        window(expected),
        window(actual)
    )
}

#[test]
fn fixtures_match_their_golden_output() {
    let dirs = fixture_dirs();
    assert!(!dirs.is_empty(), "no fixtures found");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let limits = Limits::default();
    for dir in dirs {
        let output = render(&dir);
        assert_eq!(output, render(&dir), "{}: not deterministic", dir.display());
        let package = Package::read(&output, &limits).unwrap();
        for name in package.part_names() {
            if name.ends_with(".xml") || name.ends_with(".rels") {
                let xml = package.part(name).unwrap();
                assert_eq!(well_formed(xml), Ok(()), "{}: {name}", dir.display());
                let text = String::from_utf8_lossy(xml);
                assert!(
                    !text.contains("{{"),
                    "{}: {name} keeps a tag",
                    dir.display()
                );
            }
        }
        let golden_path = dir.join("expected.docx");
        if update || !golden_path.exists() {
            std::fs::write(&golden_path, &output).unwrap();
            continue;
        }
        let golden = Package::read(&std::fs::read(&golden_path).unwrap(), &limits).unwrap();
        let names: Vec<&str> = package.part_names().collect();
        let golden_names: Vec<&str> = golden.part_names().collect();
        assert_eq!(names, golden_names, "{}: parts differ", dir.display());
        for name in names {
            let (expected, actual) = (golden.part(name).unwrap(), package.part(name).unwrap());
            assert!(
                expected == actual,
                "{}: {name} differs from the golden {}",
                dir.display(),
                first_difference(expected, actual)
            );
        }
    }
}
