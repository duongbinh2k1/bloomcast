//! End-to-end tests of the `bloomcast` binary.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn fixture(case: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(case)
        .join(file)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bloomcast-cli-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A one-part template with `body` inside `<w:body>`, written to a temp file.
fn template(name: &str, body: &str) -> PathBuf {
    let entries: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#)),
    ];
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (entry, data) in entries {
        writer
            .start_file(entry, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.as_bytes()).unwrap();
    }
    let path = scratch(name);
    std::fs::write(&path, writer.finish().unwrap().into_inner()).unwrap();
    path
}

fn bloomcast(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bloomcast"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(stdin.unwrap_or_default()).unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

// ---------- lint ----------

#[test]
fn lint_clean_template_succeeds() {
    let out = bloomcast(
        &["lint", path(&fixture("invoice-basic", "template.docx"))],
        None,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("0 errors, 0 warnings"),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn lint_reports_errors_with_locations_and_fails() {
    let t = template(
        "broken.docx",
        "<w:p><w:r><w:t>{{#each items}}{{name}}</w:t></w:r></w:p><w:p><w:r><w:t>{{ a b }}</w:t></w:r></w:p>",
    );
    let out = bloomcast(&["lint", path(&t)], None);
    assert_eq!(out.status.code(), Some(1));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("E001") && stdout.contains("E002"),
        "{stdout}"
    );
    assert!(
        stdout.contains("word/document.xml, paragraph 2"),
        "{stdout}"
    );
    assert!(stdout.contains("2 errors, 0 warnings"), "{stdout}");
}

#[test]
fn lint_json_output() {
    let t = template(
        "broken-json.docx",
        "<w:p><w:r><w:t>{{ a b }}</w:t></w:r></w:p>",
    );
    let out = bloomcast(&["lint", "--format", "json", path(&t)], None);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["errors"][0]["code"], "E001");
    assert_eq!(report["errors"][0]["location"]["paragraph"], 1);
    assert_eq!(report["warnings"], Value::Array(vec![]));
    assert_eq!(report["ok"], false);
}

#[test]
fn lint_warnings_pass_unless_denied() {
    // A tag split over runs with different formatting: W103.
    let body =
        "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>{{na</w:t></w:r><w:r><w:t>me}}</w:t></w:r></w:p>";
    let t = template("warning.docx", body);
    let out = bloomcast(&["lint", path(&t)], None);
    assert!(out.status.success(), "{}", text(&out.stdout));
    assert!(text(&out.stdout).contains("W103"));
    let denied = bloomcast(&["lint", "--deny-warnings", path(&t)], None);
    assert_eq!(denied.status.code(), Some(1));
}

#[test]
fn check_is_an_alias_of_lint() {
    let out = bloomcast(
        &["check", path(&fixture("invoice-basic", "template.docx"))],
        None,
    );
    assert!(out.status.success());
}

#[test]
fn lint_unreadable_file_fails_with_its_name() {
    let out = bloomcast(&["lint", "/nonexistent/x.docx"], None);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("/nonexistent/x.docx"));
    let not_docx = scratch("not.docx");
    std::fs::write(&not_docx, b"hello").unwrap();
    let out = bloomcast(&["lint", path(&not_docx)], None);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("E006"), "{}", text(&out.stderr));
}

// ---------- render ----------

#[test]
fn render_reads_stdin_and_writes_stdout() {
    let data = std::fs::read(fixture("invoice-basic", "data.json")).unwrap();
    let t = fixture("invoice-basic", "template.docx");
    let out = bloomcast(
        &["render", "-t", path(&t), "-d", "-", "-o", "-"],
        Some(&data),
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let file = scratch("from-files.docx");
    let data_path = fixture("invoice-basic", "data.json");
    let out2 = bloomcast(
        &[
            "render",
            "-t",
            path(&t),
            "-d",
            path(&data_path),
            "-o",
            path(&file),
        ],
        None,
    );
    assert!(out2.status.success(), "{}", text(&out2.stderr));
    assert!(out.stdout.starts_with(b"PK"));
    assert_eq!(
        out.stdout,
        std::fs::read(&file).unwrap(),
        "same output either way"
    );
}

#[test]
fn render_data_warnings_go_to_stderr_and_strict_fails() {
    let t = template("vars.docx", "<w:p><w:r><w:t>{{name}}</w:t></w:r></w:p>");
    let o = scratch("vars-out.docx");
    let out = bloomcast(
        &["render", "-t", path(&t), "-d", "-", "-o", path(&o)],
        Some(b"{}"),
    );
    assert!(out.status.success());
    assert!(text(&out.stderr).contains("W101"), "{}", text(&out.stderr));
    let strict = bloomcast(
        &[
            "render",
            "--strict",
            "-t",
            path(&t),
            "-d",
            "-",
            "-o",
            path(&scratch("strict.docx")),
        ],
        Some(b"{}"),
    );
    assert_eq!(strict.status.code(), Some(1));
    assert!(text(&strict.stderr).contains("E011"));
    assert!(
        !scratch("strict.docx").exists(),
        "no output file on failure"
    );
}

#[test]
fn render_rejects_bad_json_pdf_output_and_unknown_locale() {
    let t = template(
        "vars2.docx",
        "<w:p><w:r><w:t>{{n | number:1}}</w:t></w:r></w:p>",
    );
    let bad = bloomcast(
        &["render", "-t", path(&t), "-d", "-", "-o", "-"],
        Some(b"{oops"),
    );
    assert_eq!(bad.status.code(), Some(1));
    assert!(
        text(&bad.stderr).contains("invalid JSON"),
        "{}",
        text(&bad.stderr)
    );
    let pdf = bloomcast(
        &["render", "-t", path(&t), "-d", "-", "-o", "out.pdf"],
        Some(b"{}"),
    );
    assert_eq!(pdf.status.code(), Some(1));
    assert!(text(&pdf.stderr).contains("PDF"), "{}", text(&pdf.stderr));
    let locale = bloomcast(
        &[
            "render",
            "--locale",
            "xx",
            "-t",
            path(&t),
            "-d",
            "-",
            "-o",
            "-",
        ],
        Some(b"{}"),
    );
    assert_eq!(locale.status.code(), Some(1));
    assert!(
        text(&locale.stderr).contains("E010"),
        "{}",
        text(&locale.stderr)
    );
}

#[test]
fn render_with_locale() {
    let t = template(
        "num.docx",
        "<w:p><w:r><w:t>{{n | number:1}}</w:t></w:r></w:p>",
    );
    let o = scratch("num-en.docx");
    let out = bloomcast(
        &[
            "render",
            "--locale",
            "en-US",
            "-t",
            path(&t),
            "-d",
            "-",
            "-o",
            path(&o),
        ],
        Some(br#"{"n": 1234.5}"#),
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let check = bloomcast(&["lint", path(&o)], None);
    assert!(check.status.success());
    let bytes = std::fs::read(&o).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut document = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("word/document.xml").unwrap(),
        &mut document,
    )
    .unwrap();
    assert!(document.contains("1,234.5"), "{document}");
}

#[test]
fn schema_prints_the_data_schema() {
    let t = template(
        "schema.docx",
        "<w:p><w:r><w:t>{{name}} {{total | money}}</w:t></w:r></w:p>",
    );
    let out = bloomcast(&["schema", path(&t)], None);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let schema: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(schema["required"], serde_json::json!(["name", "total"]));
}

#[test]
fn lint_checks_data_against_the_template() {
    let t = template(
        "lint-data.docx",
        "<w:p><w:r><w:t>{{name}} {{total | money}}</w:t></w:r></w:p>",
    );
    let bad = br#"{"total": "n/a"}"#;
    let out = bloomcast(&["lint", path(&t), "--data", "-"], Some(bad));
    // Data problems are warnings unless --strict.
    assert!(out.status.success(), "{}", text(&out.stdout));
    let report = text(&out.stdout);
    assert!(
        report.contains("W101 /name: missing from the data"),
        "{report}"
    );
    assert!(report.contains("W102 /total"), "{report}");
    let strict = bloomcast(&["lint", path(&t), "--data", "-", "--strict"], Some(bad));
    assert_eq!(strict.status.code(), Some(1));
    assert!(text(&strict.stdout).contains("E011 /name"));
    let good = bloomcast(
        &["lint", path(&t), "--data", "-", "--deny-warnings"],
        Some(br#"{"name": "A", "total": 5}"#),
    );
    assert!(good.status.success(), "{}", text(&good.stdout));
}

// ---------- sub-templates ----------

#[test]
fn sub_templates_come_from_the_template_folder_or_partials() {
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    // Written next to each other in the scratch folder.
    template("cli-terms.docx", &p("Terms for {{name}}"));
    let main = template("cli-main.docx", &p("{{> cli-terms}}"));
    let schema = bloomcast(&["schema", path(&main)], None);
    assert!(
        text(&schema.stdout).contains("\"name\""),
        "{}",
        text(&schema.stderr)
    );
    let out = bloomcast(
        &["render", "-t", path(&main), "-d", "-", "-o", "-"],
        Some(br#"{"name":"Ann"}"#),
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let empty = scratch("cli-no-partials");
    std::fs::create_dir_all(&empty).unwrap();
    let lint = bloomcast(&["lint", path(&main), "--partials", path(&empty)], None);
    assert!(!lint.status.success());
    assert!(
        text(&lint.stdout).contains("E012"),
        "{}",
        text(&lint.stdout)
    );
}
