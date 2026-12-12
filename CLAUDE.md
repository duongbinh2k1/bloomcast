# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Project: **docgen** (working name) — an open-source (Apache-2.0) engine that fills JSON data into Office templates (DOCX first, XLSX/PPTX from v1.0) and outputs DOCX/PDF, keeping the template's formatting intact.

The user communicates in Vietnamese; reply in Vietnamese. Repo files (code, docs source, this file) are in English.

## Current status
Git repo on `main`, Rust workspace, edition 2024 (toolchain 1.100, MSRV 1.89). Done: **S0** workspace/CI/LICENSE; **S1** `docgen-ooxml` (package read/write with safety limits); **S2** `docgen-core::normalize` (split tags merged into the first run, byte range per tag, E001/E009/W103); **S3** `docgen-core::syntax` (tag parser, AST with canonical `Display`, block checks E001–E004/E007); **S4** `docgen-core::ir` (scope resolution, IR nodes, `Engine::compile` → serializable `CompiledTemplate`, E005). **S5** `docgen-core::render` (data context, loops/conditions, escaping/NFC, unique IDs, empty cell/table repair, lenient/strict W101/W102/E011, `scope=` on `#if`/`#unless`, `strip_comments` on by default + W104, `Engine::render`), `docgen-cli` (`render`, `check`) and golden fixtures in `fixtures/`; **S6** `docgen-core::format` (locales vi-VN/en-US, exact-decimal `number`/`money`, `date`, Vietnamese `words`, host formatter registry `Options::with_formatter`). **S7** `docgen-core::image` (`{{%img}}` in text and sample-picture swap through alt text, sizes, PNG/JPEG/GIF/BMP from base64 or `Options::with_image_resolver`, media parts/relationships/content types; headers/footers rendered with the root context). **S8** CLI `lint` (text/JSON, `--deny-warnings`, alias `check`) and `render` (stdin/stdout `-`, `--locale`), 9 golden fixtures compared after XML normalization. **S9** `docgen-convert` (`Converter` trait, Gotenberg backend, `Router`) and `docgen-server` (axum: `/healthz`, `/v1/render` JSON/multipart → DOCX/PDF/PDF-A, `/v1/lint`, JSON errors with status codes, body limit, timeout, render concurrency limit, optional API key), `docker/compose.yaml` (verified with `podman compose`: all fixtures and the private samples convert to PDF/PDF-A). **S10** `bindings/node` (napi-rs 3: `Engine`, `compile`, `render`, `renderWithReport`, `renderAsync`, `lint`, `DocgenError`; JS wrapper `index.js` + `index.d.ts`), CI job for Node on 3 OSes, `release.yml` (prebuilt Node binaries incl. musl, CLI binaries, server image, draft GitHub release), `CHANGELOG.md`. Rich-text tags `{{~…}}` fail with E999 until v1. **Typst fast path started early** (crate `crates/typst` = `docgen-typst`, experimental; status and numbers in `docs/06-converters.md`): T1–T5 mostly done (paragraphs, styles, tables, lists, footnotes, headers/footers with page numbers, pictures, straight line shapes, paragraph borders/shading, sections); endnotes and columns still to do; the server registers it as `engine=typst` when `DOCGEN_FONT_DIR` is set, and `engine=auto` tries `DOCGEN_AUTO_ORDER` (default `typst,libreoffice`), falling back when Typst reports the document outside its subset (T6). Fuzzing: 1 h on all three targets in podman (Dec 2026), ~127M runs, no crash. Not released yet: needs the final name (npm/crates.io) and PDFs printed from Word for G2. M0 gates G1/G2 are not passed yet. The name `docgen` is temporary — it is taken on crates.io, so every crate has `publish = false`.

## Read before doing anything
1. `docs/README.md` (English source; Vietnamese translation in `docs/vi/`) — index, reading order, glossary (template, tag, compile, render, convert, safe subset, run)
2. `docs/03-architecture.md` — overall architecture, planned repo layout
3. `docs/04-template-syntax.md` — syntax spec (source of truth for the parser, error/warning codes, JSON Schema inference)
4. `docs/05-rendering-engine.md` — DOCX compile/render pipeline and known OOXML pitfalls
5. `docs/13-office2pdf-notes.md` (before touching the Typst backend), `docs/14-docx-handlebars-notes.md` (before touching run normalization/rendering), `docs/15-template-survey.md` (lessons from real templates)
6. `docs/09-roadmap.md` + `docs/12-development-plan.md` — current milestone and next sprint; `docs/11-feasibility.md` §5 lists the go/no-go gates after M0
7. `docs/adr/` — settled decisions; to change one, write a new ADR (`NNNN-name.md`, same format: Status/Date/Context/Decision/Consequences) rather than editing an old one; write new ADRs in both languages (`docs/adr/` and `docs/vi/adr/`)

## Architecture (big picture)
- **Rust workspace**: `crates/ooxml` (low-level zip + quick-xml) → `crates/core` (parser, IR, renderer, linter, schema, formatters) → `crates/convert` (`Converter` trait, Gotenberg) / `crates/typst` (in-process Typst backend) / `crates/server` (axum) / `crates/cli` (clap); `bindings/{node,python,wasm}` (napi-rs, PyO3+maturin, wasm-bindgen); `fixtures/`; `docker/`.
- **Compile once, render many**: compile = unzip → run normalization → parse tags → resolve block scopes → build the **IR** (static XML byte segments interleaved with dynamic nodes) → lint + generate JSON Schema → cache by `sha256(template) + engine version + config`. Render only walks the IR and concatenates bytes, streaming — no full DOM.
- **Run normalization** is the hardest part: Word splits `{{tag}}` across several `<w:r>`; merge the tag text into the first run (keeping the first run's `<w:rPr>`). Details and the list of pitfalls (duplicate IDs when cloning, empty `<w:tc>`, fields, numbering…) are in `docs/05-rendering-engine.md`.
- **`docgen-core` is pure**: no file/network I/O (images come in as bytes or via a host callback); it must compile to `wasm32`.
- **PDF** layout is never done by the engine itself: it goes through the `Converter` trait; a router picks Typst (fast path, safe subset) or LibreOffice/Gotenberg: `auto` tries Typst in strict mode and falls back on `ConvertError::Unsupported`. The fast path is an **in-house Typst backend** (DOCX → DocModel → Typst markup → `typst` crate) on the same `ooxml` crate as core, **using office2pdf's code as a reference** only, not as a dependency or vendored copy (ADR-0006, superseding ADR-0005); `core` does not depend on Typst. See `docs/06-converters.md`.
- **In-house OOXML layer on quick-xml**, not a full object model like docx-rs: untouched parts must stay byte-identical. Safety limits (zip bomb, zip slip, DTD) are in `docs/03-architecture.md`.

## Conventions
- Core language: **Rust**. Server: Rust + axum.
- Bilingual docs: **English in `docs/` is the source of truth**, Vietnamese in `docs/vi/` (same file names, including `docs/vi/adr/`). Edit the English version first and update the Vietnamese one in the same change; if they disagree, English wins. Code, APIs, crates and identifiers are in English.
- Handlebars-like `{{ }}` syntax + `|` formatter pipes (ADR-0003), not 100% Handlebars-compatible.
- Every new syntax feature must update `docs/04-template-syntax.md` + add a fixture under `fixtures/`.
- The engine must never lose template formatting: every renderer change needs golden XML / snapshot tests (see `docs/08-testing-fidelity.md`).
- **External code as reference** (office2pdf, docx-handlebars…): read to learn, then rewrite to fit docgen's architecture. If a substantial passage is copied verbatim from an Apache-2.0/MIT project, credit the source and keep the license notice at the top of the file. docxtpl (LGPL) and Carbone (CCL): ideas only, never copy code.
- Sample templates sent by the user (real files from their organization) **never** go into the repo — not their names, field names or text: only record general lessons (`docs/15-template-survey.md`); public fixtures are built from scratch with made-up data.
- Templates are untrusted input: no code execution, no arbitrary function calls, no file/network access from a template; the tag parser and zip/XML reading must be fuzzed (`cargo fuzz`).

## Testing
- Fixtures: `fixtures/<case>/` with `template.docx`, `data.json`, `expected.docx` (golden, hand-reviewed), `reference-word.pdf`, `meta.toml` (description, features, diff thresholds).
- Golden XML compares normalized `document.xml` (rsids stripped, attributes sorted). Visual: PDF → PNG, pixel/SSIM compare against `reference-word.pdf`.
- The Vietnamese number-to-words formatter has its own test table (`crates/core/tests/format.rs`). Benchmarks use `criterion`.

## Commands
- `cargo test --workspace` — all tests
- `cargo test -p docgen-ooxml <test_name>` — a single test (same for `docgen-core`)
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all` — CI runs both (`.github/workflows/ci.yml`)
- `cargo build -p docgen-core --target wasm32-unknown-unknown` — CI checks core builds for wasm (the local machine uses Homebrew Rust without the wasm target)
- `cargo run -p docgen-ooxml --example inspect -- file.docx` — lists parts/relationships and checks the round trip is byte-identical (use for real templates kept outside the repo)
- `cargo run -p docgen-core --example normalize -- file.docx [--out out.docx]` — normalizes and parses a real template (kept outside the repo), printing each tag, its canonical form and diagnostics
- `cargo run -p docgen-core --example compile -- file.docx [--ir]` — compiles a template, prints the IR summary (or full dump) and checks the expanded IR is well-formed XML
- `cd crates/ooxml && cargo +nightly fuzz run read_package`, `cd crates/core && cargo +nightly fuzz run parse_tag` (or `normalize_part`) — fuzz targets (fuzz crates are outside the workspace); without rustup/nightly: `podman build -t docgen-fuzz -f docker/fuzz.Dockerfile docker && podman run --rm -v "$PWD":/src -v docgen-fuzz-target:/target docgen-fuzz sh docker/fuzz.sh 3600` (all three targets in parallel, seeded from `fixtures/` and `docs/04`)
- `cargo run -p docgen-cli -- render -t t.docx -d d.json|- -o out.docx|- [--strict] [--keep-comments] [--image-dir DIR] [--locale en-US]`; `cargo run -p docgen-cli -- lint t.docx [--format json] [--deny-warnings]`; CLI end-to-end tests: `cargo test -p docgen-cli`
- `cargo test -p docgen-core --test fixtures` — golden fixtures; `UPDATE_GOLDEN=1` rewrites only changed `expected.docx` and lists them (review before committing); XML parts are compared with rsids dropped and attributes sorted; `cargo run -p docgen-core --example build_fixture -- fixtures/<case>` packs `src/*.xml` (and `src/media/*`, linked as `rIdMedia1`…) into `template.docx`
- `DOCGEN_ADDR=127.0.0.1:8080 [DOCGEN_GOTENBERG_URL=http://localhost:3000] cargo run -p docgen-server` — the server (env vars in `crates/server/src/main.rs`); `podman compose -f docker/compose.yaml up -d --build` (or `docker compose`) — server + Gotenberg with fonts on :8080; `cargo test -p docgen-server` / `-p docgen-convert` use a fake Gotenberg
- `cd bindings/node && npm run build:debug && npm test` — Node binding (`node --test`); the binding has its own lint levels (napi macros need `allow(unsafe_code)`)
- `cargo run --release -p docgen-typst --example topdf -- in.docx out.pdf --fonts DIR [--best-effort] [--typ out.typ] [--repeat N]` — Typst backend on one file with per-phase timings (dump the `.typ` to debug layout); its tests use `typst-assets` fonts
- Error codes added so far: E006 unsupported/encrypted format, E007 safety limit exceeded, E008 malformed/unsafe package, E009 non-text element inside a tag, E010 invalid option, E011 data error in strict mode, W101 missing field, W102 wrong value type (incl. formatter input) (`docs/04-template-syntax.md` §9)
