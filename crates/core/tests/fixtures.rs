//! Golden fixtures (`fixtures/<case>/`, `docs/08-testing-fidelity.md`): render
//! `template.docx` (or `.xlsx`, `.pptx`) with `data.json` and compare every
//! part with `expected.docx` (same extension).
//! `UPDATE_GOLDEN=1 cargo test -p bloomcast-core --test fixtures` rewrites the
//! goldens; review the diff by hand before committing.

use std::path::{Path, PathBuf};

use bloomcast_core::ooxml::{Limits, Package};
use bloomcast_core::{Engine, Options};

fn fixture_dirs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| extension(path).is_some())
        .collect();
    dirs.sort();
    dirs
}

/// The template's format: `docx`, `xlsx` or `pptx`.
fn extension(dir: &Path) -> Option<&'static str> {
    ["docx", "xlsx", "pptx"]
        .into_iter()
        .find(|e| dir.join(format!("template.{e}")).is_file())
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
    // Sub-templates of the case: `partials/<name>/template.docx`.
    let partials = dir.join("partials");
    let options = options.with_partials(move |name: &str| {
        std::fs::read(partials.join(name).join("template.docx")).ok()
    });
    let engine = Engine::new(options);
    let template =
        std::fs::read(dir.join(format!("template.{}", extension(dir).unwrap()))).unwrap();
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

/// XML for comparison: `rsid*` attributes (Word's edit-session marks) dropped
/// and attributes sorted, so goldens saved by Word compare by content.
fn normalized(part: &str, xml: &[u8]) -> Vec<u8> {
    use quick_xml::events::{BytesStart, Event};
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut writer = quick_xml::Writer::new(Vec::new());
    let sorted = |e: &BytesStart<'_>| {
        let mut attrs: Vec<(String, String)> = e
            .attributes()
            .map(|a| a.unwrap_or_else(|err| panic!("{part}: {err}")))
            .filter(|a| !a.key.local_name().as_ref().starts_with("rsid"))
            .map(|a| (a.key.as_ref().to_string(), a.value.into_owned()))
            .collect();
        attrs.sort();
        let mut out = BytesStart::new(e.name().as_ref().to_string());
        for (key, value) in &attrs {
            out.push_attribute((key.as_str(), value.as_str()));
        }
        out
    };
    loop {
        let event = reader
            .read_event()
            .unwrap_or_else(|e| panic!("{part}: {e}"));
        let event = match event {
            Event::Eof => break,
            Event::Start(e) => Event::Start(sorted(&e)),
            Event::Empty(e) => Event::Empty(sorted(&e)),
            other => other,
        };
        writer.write_event(event).unwrap();
    }
    writer.into_inner()
}

fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels")
}

/// Differences between a rendered package and its golden, one line each.
fn differences(golden: &Package, actual: &Package) -> Vec<String> {
    let names: Vec<&str> = actual.part_names().collect();
    let golden_names: Vec<&str> = golden.part_names().collect();
    if names != golden_names {
        return vec![format!(
            "parts differ: golden {golden_names:?}, now {names:?}"
        )];
    }
    names
        .into_iter()
        .filter_map(|name| {
            let (expected, now) = (golden.part(name).unwrap(), actual.part(name).unwrap());
            let (expected, now) = if is_xml(name) {
                (normalized(name, expected), normalized(name, now))
            } else {
                (expected.to_vec(), now.to_vec())
            };
            (expected != now)
                .then(|| format!("{name} differs {}", first_difference(&expected, &now)))
        })
        .collect()
}

#[test]
fn every_fixture_is_described() {
    for dir in fixture_dirs() {
        let meta = std::fs::read_to_string(dir.join("meta.toml"))
            .unwrap_or_else(|e| panic!("{}: meta.toml: {e}", dir.display()));
        for key in ["description", "features"] {
            assert!(
                meta.lines().any(|l| l.trim_start().starts_with(key)),
                "{}: meta.toml has no {key}",
                dir.display()
            );
        }
        assert!(
            dir.join("data.json").is_file(),
            "{}: no data.json",
            dir.display()
        );
        assert!(
            dir.join("src/document.xml").is_file() || dir.join("src/package").is_dir(),
            "{}: no src/document.xml or src/package/",
            dir.display()
        );
    }
}

#[test]
fn normalization_ignores_rsids_and_attribute_order() {
    let a = br#"<w:p w:rsidR="00AB" w:rsidRDefault="00CD"><w:r w:rsidRPr="1"><w:t xml:space="preserve">x</w:t></w:r></w:p>"#;
    let b = br#"<w:p><w:r><w:t xml:space="preserve">x</w:t></w:r></w:p>"#;
    assert_eq!(normalized("a", a), normalized("b", b));
    let c = br#"<w:ext cx="1" cy="2"/>"#;
    let d = br#"<w:ext cy="2" cx="1"/>"#;
    assert_eq!(normalized("c", c), normalized("d", d));
    assert_ne!(
        normalized("c", c),
        normalized("e", br#"<w:ext cx="1" cy="3"/>"#)
    );
}

#[test]
fn fixtures_match_their_golden_output() {
    let dirs = fixture_dirs();
    assert!(!dirs.is_empty(), "no fixtures found");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let limits = Limits::default();
    let mut failures = Vec::new();
    for dir in dirs {
        let case = dir.file_name().unwrap().to_string_lossy().into_owned();
        let output = render(&dir);
        assert_eq!(output, render(&dir), "{case}: not deterministic");
        let package = Package::read(&output, &limits).unwrap();
        for name in package.part_names().filter(|n| is_xml(n)) {
            let xml = package.part(name).unwrap();
            assert_eq!(well_formed(xml), Ok(()), "{case}: {name}");
            assert!(
                !String::from_utf8_lossy(xml).contains("{{"),
                "{case}: {name} keeps a tag"
            );
        }
        let golden_path = dir.join(format!("expected.{}", extension(&dir).unwrap()));
        let changes = match std::fs::read(&golden_path) {
            Ok(bytes) => differences(&Package::read(&bytes, &limits).unwrap(), &package),
            Err(_) => vec!["no expected.docx yet".to_string()],
        };
        if changes.is_empty() {
            continue;
        }
        if update {
            std::fs::write(&golden_path, &output).unwrap();
            eprintln!("updated golden: {case} ({})", changes.join("; "));
        } else {
            failures.push(format!("{case}:\n  {}", changes.join("\n  ")));
        }
    }
    assert!(
        failures.is_empty(),
        "outputs differ from their goldens (UPDATE_GOLDEN=1 rewrites them; review the diff):\n{}",
        failures.join("\n")
    );
}
