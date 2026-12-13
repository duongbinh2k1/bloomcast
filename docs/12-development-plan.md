# 12 — Detailed development plan

> Tiếng Việt: [vi/12-development-plan.md](vi/12-development-plan.md)

> Breaks `09-roadmap.md` down into work batches (sprints of ~1–2 weeks, one dev). Each batch has a **verifiable output**. From v0.2 onward the plan is only an outline, to be detailed after v0.1.
> Principle: work vertically — get an end-to-end path `template.docx + data.json → out.docx` early, then add features.

## M0 — Spike & survey (2 weeks)

| # | Task | Output |
|---|---|---|
| M0.1 | Collect 10 real templates (5 kinds: contract, invoice, quotation, minutes, official letter; at least 2 files with track changes/fields/merged cells). Hide real data | `fixtures/_real/` (not committed if it contains sensitive data) + `reference-word.pdf` printed from Word |
| M0.2 | Run docx-handlebars, docxtpl, docxtemplater (free), poi-tl, Carbone CE on 5 templates | Comparison table in `10-open-questions.md` → answers gate G3 |
| M0.3 | Run office2pdf and Gotenberg on 10 templates, measure time, compare with Word's PDF | Diff images + score table → answers G2; list of Word features real templates use → settles the safe subset |
| M0.4 | Run normalization spike (Rust, throwaway code): find `{{...}}` in 10 templates, print locations | Report of tags found/missed → G1 |
| M0.5 | Choose a name, check crates.io/npm/PyPI/GitHub | Settles Q1 (G4) |
| M0.6 | Read reference code: office2pdf (DOCX→IR→Typst architecture, `World`, fonts, styles/numbering/tables/sections), docx-handlebars (run merging) | `docs/13-office2pdf-notes.md` + run merging notes for S2 |
| M0.7 | Record decisions: ADRs for Q6 (hand-written parser), Q8 (own OOXML layer) | New ADRs in `docs/adr/` |

> M0.1 batch 1 (2026-12-12): received the first set of sample templates (kept out of the repo); lessons in `15-template-survey.md`. Still missing templates authored in Word with track changes/fields.

**Gates**: see `11-feasibility.md` §5. Start v0.1 only when G1 and G3 pass.

## v0.1 — Usable (10–14 weeks)

### S0 — Repo setup (3–4 days)
- `git init`, workspace `Cargo.toml` (edition 2024, toolchain pinned with `rust-toolchain.toml`), empty crates `ooxml`, `core`, `cli`.
- CI (GitHub Actions): `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`, build `core` for `wasm32-unknown-unknown` (stops core from accidentally using I/O from day one).
- `LICENSE` (Apache-2.0), `README`, a short `CONTRIBUTING`, issue templates.
- Real commands added to `CLAUDE.md`.

**Done when**: CI is green on the empty repo, including the wasm build.

### S1 — `ooxml`: safe package read/write (1 week)
- Read zip with the limits in `03-architecture.md` §Safety limits (size, compression ratio, entry count, zip slip).
- Package model: list of parts (bytes), `[Content_Types].xml`, relationships (`_rels/*.rels`), part lookup by relationship (document, header/footer, media).
- Re-write the zip: `[Content_Types].xml` first, untouched parts byte-identical.
- Reject XML containing `<!DOCTYPE`.
- Detect OLE2 files (legacy `.doc`, encrypted DOCX) → E006 instead of a confusing zip error.

**Tests**: round-trip every fixture → the output zip re-opens, parts are byte-identical; `cargo fuzz` target for zip reading.

### S2 — Run normalization + tag finding (2 weeks)
- Walk `<w:p>` with streaming quick-xml, build the flat string + offset map → (run, position).
- Find `{{ ... }}` (configurable delimiters, `\{{` escape), merge tags spanning runs into the first run, drop `proofErr`/`bookmark` inside tags, leave fields alone.
- Apply to `document.xml`, headers, footers.

**Tests**: unit tests for each kind of run split (spell-check, rsid, bookmarks, differing formatting inside a tag); the cases docx-handlebars gets wrong (`14-docx-handlebars-notes.md` §8: lone `{`, `w:delText`, tab/br inside a tag, tag inside a field, unclosed `{{`); the 4 differing-formatting patterns in `15-template-survey.md` §2.2 → check W103; XML golden on fixtures; property test: text with no tags → output identical to input.

### S3 — Tag parser + located errors (1–1.5 weeks)
- Hand-written parser: variables, paths (`a.b`, `[n]`, `../`, `@root`), `??`, pipe formatters + arguments, `#each`/`#if`/`else if`/`#unless`/`/...`, comments `{{! }}`, images `{{% }}`, accepts smart quotes.
- A `Span`/`Location` type (part, paragraph/table/row/cell, surrounding text) shared by every error; error codes E001–E006 per `04-template-syntax.md` §9.

**Tests**: table of valid/invalid syntax; parser fuzz target; snapshot tests of error messages (`insta`).

### S4 — Scope + IR (2 weeks)
- Pair opening/closing tags into a block tree; determine scope per the table in `04-template-syntax.md` §3 (inline, paragraph, row, multiple rows, table, explicit `scope=`); E005 for invalid scopes.
- Build the IR: static segments (bytes) interleaved with dynamic nodes; mark paragraphs/rows containing only control tags for removal.
- `CompiledTemplate` is serializable (for caching later).

**Tests**: a fixture for each row of the scope table, including loops whose opening/closing tags sit on two separate rows and tables inside a locked content control; XML golden.

### S5 — Render: variables, loops, conditions (1.5 weeks)
- Data context (`serde_json::Value`), `@index/@number/@first/@last/@length`, `../`, `@root`, truthiness.
- XML escaping, `\n` → `<w:br/>`, `xml:space="preserve"`, NFC normalization.
- Regenerate IDs when duplicating (`w14:paraId`, `wp:docPr id`, bookmarks); every `<w:tc>` keeps at least one `<w:p>`.
- Lenient (W101) / strict mode.
- `strip_comments`: remove `comments*.xml`, their relationships and content types, and every `commentRangeStart/End`/`commentReference` in the body; emit W104 when the template has comments.

**Milestone output**: **the first end-to-end run** `bloomcast render -t t.docx -d d.json -o out.docx` (a minimal CLI is built here). Opens in Word/LibreOffice without errors.

### S6 — Formatters (1 week)
- Formatter registry + host API for registering formatters.
- `money`, `number`, `date`, `words:"vi"`, `upper/lower/title`, `trim`, `truncate`, `default`, `checkbox`; `vi-VN` locale by default.
- Dedicated test table for Vietnamese number → words (0, 10, 15, 21, 101, 1.005, millions/billions, negatives, decimals, "lăm/nhăm", "mốt", "linh/lẻ").

### S7 — Images + headers/footers (1–1.5 weeks)
- `{{%img}}` in its own paragraph/table cell: add to `word/media/`, new relationship id, `[Content_Types]` for the image type, `<w:drawing>` with EMU sizes; replacing a sample image via alt text keeps `wp:extent`.
- `ImageResolver` trait for `{"ref": ...}`; core never fetches URLs.
- Headers/footers rendered with the root context.

### S8 — Complete CLI + fixture suite (1 week)
- `bloomcast lint` (basic level: syntax/scope errors), `bloomcast render`, data from file/stdin.
- Fixture suite per `08-testing-fidelity.md` for every case group; XML golden harness (normalization: drop rsid, sort attributes) + a reviewed golden-update command.

### S9 — Minimal server + Gotenberg (1–1.5 weeks)
- `server` crate (axum): `POST /v1/render` with an inline template (base64/multipart), `output=docx|pdf`, `422` errors with locations; `/healthz`; body size limit; timeout.
- `convert` crate: `Converter` trait, Gotenberg backend (`reqwest`), a simple `Router` (Gotenberg only).
- `docker/compose.yaml`: server + `gotenberg/gotenberg:8` + Carlito/Caladea/Liberation/Noto fonts.

### S10 — Node binding + v0.1 release (1.5–2 weeks)
- `bindings/node` with napi-rs: `Engine`, `compile`, `render`, `lint` as in `07-api.md`.
- CI prebuilt binaries for linux-x64/arm64 (gnu + musl), macOS x64/arm64, windows-x64.
- Release: crates.io (`ooxml`, `core`, `cli`), npm, server Docker image; CHANGELOG; minimal docs site.

**Definition of done for v0.1**: the full v0.1 checklist in `09-roadmap.md` + the 10 real M0 templates render correctly (reviewed by hand) + fuzzing runs ≥ 1 hour without a crash.

## v0.2 — Template author experience (outline)
1. Full linter + JSON Schema generation + data validation against the schema. **Done: JSON Schema and data checks (`docs/04-template-syntax.md` §10; CLI, server, Node), W105 for tracked changes, W201 from the PDF backends in the server's `/v1/lint`.**
2. Server: versioned template management (`TemplateStore` on the filesystem), `/lint`, `/schema`, API keys, OpenAPI (`utoipa`). **Done (`07-api.md` §Templates): store in `BLOOMCAST_TEMPLATE_DIR`, compiled-template cache, `GET /openapi.json` written by hand and checked against the routes.**
3. Python binding (PyO3 + maturin), WASM (wasm-bindgen) + a preview demo page. **Done (`07-api.md` §Python, §WASM); CI tests both.**
4. Visual regression: PDF → PNG, pixel/SSIM comparison; fidelity report in CI.
5. **Our own Typst backend** (ADR-0006, 6–10 weeks), in this order, each step with fixtures + visual tests against Word and office2pdf:
   - T1: `World` + `FontSet` + page/margins + basic paragraphs/runs → first PDF. **Done (crate `bloomcast-typst`), together with T2, T3, T4 (lists) and most of T5 (pictures, headers/footers, `PAGE`/`NUMPAGES`, footnotes); T6 done (`engine=auto` tries Typst, falls back to LibreOffice); status in `06-converters.md`.**
   - T2: style inheritance (`styles.xml`, docDefaults), alignment, spacing, line spacing.
   - T3: tables (column widths, borders, shading, horizontal/vertical merges, repeated header).
   - T4: lists (bullets, basic multi-level numbering).
   - T5: inline images, headers/footers, PAGE/NUMPAGES, page breaks.
   - T6: detection of features outside the subset shared with the linter (W201), explicit `engine=typst`.
6. `pagebreak`, multi-row/table loops, complete strict mode. **Done: `{{pagebreak}}` (`04-template-syntax.md` §6, fixture `page-breaks`) and `scope="section"` (§3, fixture `section-loop`); multi-row and whole-table loops and strict mode (E011) were already in S5.**

## v0.3 — Stable fast path (outline)
1. The router picks the backend from the lint report (W201 per the subset measured against office2pdf).
2. Batch jobs + webhooks (done: `/v1/jobs`, ADR-0007), IR cache (done) and result cache.
3. Sub-templates `{{> }}`. **Done (`04-template-syntax.md` §6, fixture `sub-templates`).**

## Dependency order
```mermaid
flowchart LR
  M0 --> S0 --> S1 --> S2 --> S3 --> S4 --> S5
  S5 --> S6 & S7 & S8
  S8 --> S9
  S5 --> S10
  S9 & S10 --> R[v0.1]
```
S6, S7, S8 can run in parallel with more people. S10 (binding) only needs a stable core API after S5.

## Ongoing
- Every syntax feature: update `04-template-syntax.md` + a fixture in the same PR.
- Every renderer change: XML golden (v0.1) / visual tests (from v0.2).
- Decision log: a new ADR for every architecture change.
- Every docs change: English first, Vietnamese (`docs/vi/`) in the same PR.
- Every sprint: update the checklist in `09-roadmap.md`.
