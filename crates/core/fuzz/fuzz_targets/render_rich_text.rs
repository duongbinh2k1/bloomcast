//! Rich text must never panic or produce broken XML on arbitrary HTML: the
//! input goes into every `{{~…}}` tag of the `rich-text` fixture (inside a
//! sentence, alone in a paragraph, in a loop, in a table cell).
//! Run: `cargo +nightly fuzz run render_rich_text` in `crates/core`.
#![no_main]

use std::sync::OnceLock;

use bloomcast_core::{CompiledTemplate, Engine};
use libfuzzer_sys::fuzz_target;

const TEMPLATE: &[u8] = include_bytes!("../../../../fixtures/rich-text/template.docx");

fn compiled() -> &'static (Engine, CompiledTemplate) {
    static COMPILED: OnceLock<(Engine, CompiledTemplate)> = OnceLock::new();
    COMPILED.get_or_init(|| {
        let engine = Engine::default();
        let compiled = engine.compile(TEMPLATE).expect("the fixture compiles");
        (engine, compiled)
    })
}

fuzz_target!(|html: &str| {
    let (engine, compiled) = compiled();
    let data = serde_json::json!({
        "summary": html, "contact": html, "description": html,
        "notes": [html], "specs": html,
    });
    // Rendering re-reads its own output; a broken XML part is an E999 error.
    if let Err(err) = engine.render(compiled, &data) {
        panic!("{err}");
    }
});
