//! A worksheet must never make compiling or rendering panic, and what is
//! rendered must stay well-formed XML: the input replaces the sheet of the
//! `spreadsheet-report` fixture, rendered with its data.
//! Run: `cargo +nightly fuzz run render_spreadsheet` in `crates/core`.
#![no_main]

use bloomcast_core::ooxml::{Limits, Package};
use bloomcast_core::{CoreError, Engine};
use libfuzzer_sys::fuzz_target;

const TEMPLATE: &[u8] = include_bytes!("../../../../fixtures/spreadsheet-report/template.xlsx");
const DATA: &[u8] = include_bytes!("../../../../fixtures/spreadsheet-report/data.json");
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn well_formed(xml: &[u8]) -> bool {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut depth = 0usize;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(_)) => depth += 1,
            Ok(quick_xml::events::Event::End(_)) => depth -= 1,
            Ok(quick_xml::events::Event::Eof) => return depth == 0,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

fuzz_target!(|sheet: &[u8]| {
    let limits = Limits::default();
    let mut package = Package::read(TEMPLATE, &limits).expect("the fixture reads");
    if package.set_part(SHEET, sheet.to_vec()).is_err() {
        return;
    }
    let Ok(template) = package.write() else { return };
    let engine = Engine::default();
    let Ok(compiled) = engine.compile(&template) else { return };
    let data: serde_json::Value = serde_json::from_slice(DATA).expect("the fixture's data");
    let rendered = match engine.render(&compiled, &data) {
        Ok(rendered) => rendered,
        Err(CoreError::Template(_)) => return, // data problems
        Err(err) => panic!("{err}"),
    };
    // Only a sheet the input made well-formed must come out well-formed.
    if !well_formed(sheet) {
        return;
    }
    let output = Package::read(&rendered.document, &limits).expect("the output reads");
    for name in [SHEET, "xl/workbook.xml"] {
        if let Some(xml) = output.part(name) {
            assert!(well_formed(xml), "{name} is broken:\n{}", String::from_utf8_lossy(xml));
        }
    }
});
