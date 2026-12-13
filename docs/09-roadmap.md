# 09 — Roadmap

> Tiếng Việt: [vi/09-roadmap.md](vi/09-roadmap.md)

> Detailed work batches are in [12-development-plan.md](12-development-plan.md); go/no-go gates in [11-feasibility.md](11-feasibility.md) §5.

## M0 — Spike & survey (2 weeks)
- [x] Collect 5–10 real templates (contracts, invoices, quotations, minutes, official letters). Batch 1 received 4 files → `15-template-survey.md`; still missing files authored in Word with track changes/fields.
- [x] Try poi-tl, docxtpl, docxtemplater (free), Carbone CE, docx-handlebars → record missing features.
- [x] Spike office2pdf + Gotenberg on real templates, compare PDFs with Word → settle the safe subset.
- [x] Read the office2pdf code → `13-office2pdf-notes.md`.
- [x] Read the docx-handlebars code (run merging) → `14-docx-handlebars-notes.md`.
- [x] Run normalization spike on real templates.
- [ ] Choose the project name (`bloomcast` is taken on crates.io), check crate/npm/PyPI name availability (Q1; `bloomcast` is a working name).

**Done when**: a spike report exists in `10-open-questions.md` and gates G1–G4 have results.

## v0.1 — Usable
- [x] Rust workspace: `ooxml`, `core`, `cli`.
- [x] Variables, `??`, each (inline/paragraph/row), if/else/unless, comments.
- [x] Formatters: money, number, date, words (vi), upper/lower/title, default, checkbox.
- [x] Images (own paragraph + replacing a sample image via alt text).
- [x] Headers/footers.
- [x] Warnings W103 (tag split across differently formatted runs), W104 + `strip_comments`.
- [x] Errors with locations.
- [x] Node binding (napi-rs).
- [x] Minimal server: `POST /v1/render` (inline template) + Gotenberg → PDF; docker compose.
- [x] Fixtures + XML golden tests.

## v0.2 — Template author experience
- [x] Full linter + JSON Schema (data checks, W105 tracked changes, W201 from the PDF backends in the server).
- [x] Versioned template management on the server, `/lint`, `/schema`, OpenAPI.
- [x] Python and WASM bindings; in-browser preview (demo page).
- [x] Visual regression tests + fidelity report (`bloomcast-fidelity`; Word reference PDFs for the fixtures still to come).
- [x] Multi-row/table loops, `pagebreak`, section loops (`scope="section"`), strict mode.
- [ ] Our own Typst backend (referencing office2pdf, ADR-0006) for the safe subset, experimental via `engine=typst`.

## v0.3 — Fast path
- [x] `bloomcast-convert` + Converter trait + Router (done early, in S9/T6).
- [x] Router picks the backend automatically; safe subset measured against office2pdf; W201 in the linter. (`engine=auto` falls back from Typst; W201 in the server's `/v1/lint`; against office2pdf see `08-testing-fidelity.md`.)
- [x] Batch jobs + webhooks (`/v1/jobs`, in memory, ADR-0007).
- [x] Sub-templates (`{{> name}}`, fixture `sub-templates`).

## v1.0
- [x] XLSX: tags in cells with typed values, row loops/conditions, formulas, merges, defined names and tables that follow rows (fixture `spreadsheet-report`).
- [x] PPTX: tags in slide text and notes, table row loops, pictures swapped through alt text, slides repeated or removed with `scope="slide"` (fixture `presentation-slides`).
- [x] Rich text/HTML in DOCX (`{{~…}}`, fixture `rich-text`).
- [x] QR codes and Code 128 barcodes (`{{%qr x}}`, `{{%barcode x}}`, fixture `qr-barcode`).
- [x] Limited arithmetic: `+ - * / %` on exact decimals, `sum`/`count`/`min`/`max`/`avg` (fixture `arithmetic`). (Vertical cell merges in row loops, `merge=`, done early: fixture `table-vertical-merge`.)
- [ ] Microsoft Graph plugin.
- [ ] Vietnamese sample templates, docs site, Java SDK (WASM + REST client).

## After v1 (ideas)
- AI suggests tags from an already filled-in document → generates template + schema.
- Word add-in to insert tags/preview.
- Digital signature integration.
