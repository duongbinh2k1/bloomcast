# Roadmap

Where Bloomcast stands and what comes next. Decisions already taken are in [`adr/`](adr/index.md); design details are in the [docs](en/index.md).

## Done

**v0.1: usable**
- [x] Rust workspace: `ooxml` (safe package read/write), `core` (normalize, parse, compile, render), `cli`.
- [x] Variables, `??`, loops (inline, paragraph, table row, table, section), `if`/`else if`/`unless`, comments.
- [x] Formatters: `money`, `number`, `date`, Vietnamese `words`, `upper`/`lower`/`title`, `default`, `checkbox`; locales vi-VN and en-US; host formatters.
- [x] Images in text and sample pictures swapped through alt text; headers and footers.
- [x] Errors and warnings with locations (E001–E012, W101–W105, W201).
- [x] Node binding; server with `POST /v1/render` and PDF through Gotenberg; Docker Compose.
- [x] Golden fixtures with normalized XML comparison.

**v0.2: template author experience**
- [x] Linter, JSON Schema inference, data checks without rendering.
- [x] Stored, versioned templates on the server; `/v1/lint`, `/v1/schema`, OpenAPI.
- [x] Python and WASM bindings; in-browser demo page.
- [x] Visual fidelity scores (`bloomcast-fidelity`).
- [x] Multi-row and table loops, `pagebreak`, section loops, strict mode.

**v0.3: fast path**
- [x] Converter trait and router: `engine=auto` tries Typst in strict mode and falls back to LibreOffice.
- [x] In-house Typst backend (experimental): paragraphs, styles, tables, lists, footnotes and endnotes, headers and footers, pictures, line shapes, borders and shading, sections, columns, tab stops, text wrap beside pictures, frames, drop caps, EMF/WMF.
- [x] Batch jobs with signed webhooks (in memory).
- [x] Sub-templates `{{> name}}`.

**Project site**
- [x] Docs site built from `docs/` (VitePress) and published on GitHub Pages, English and Vietnamese.

**v1.0 features already in**
- [x] XLSX templates: typed cells, row loops, formulas, merges, defined names and tables that follow rows.
- [x] PPTX templates: text and notes, table rows, pictures, slides repeated or removed.
- [x] Rich text from HTML, QR codes and Code 128 barcodes, exact-decimal arithmetic and aggregates, vertical cell merges.
- [x] Java binding through JNI (Java 8+, one jar for five platforms; [ADR 0008](adr/0008-java-binding-jni.md)).

## Next

- [ ] **First release.** Name checked free and held on npm (org `bloomcast`); `0.1.0-alpha.4` published the wheels to PyPI, which holds that name (gate G4); `0.1.0-alpha.5` adds `@bloomcast/node` on npm (one package with every platform's prebuild, published by trusted publishing after the first version); `0.1.0-alpha.6` brings charts in the Typst backend and the server on mimalloc, and puts the six crates on crates.io (published by trusted publishing from the next tag); `0.1.0-alpha.7` prints more Word, Excel and PowerPoint files without LibreOffice (shapes, floating tables, tall headers, table styles, array formulas) and hardens the server. Still to do: tag v0.1.0.
- [ ] **Word reference PDFs** for every fixture, so the fidelity report can score both backends against Word in CI and be published on the docs site.
- [ ] Vietnamese sample templates (contract, invoice, official letter) built from scratch.
- [ ] Host image resolvers and formatters from JavaScript and Python.
- [ ] Linter: fonts missing from the font set, legacy TCVN3 fonts, many empty paragraphs before a page break.
- [ ] **Drop LibreOffice** ([ADR 0007](adr/0007-drop-libreoffice.md), proposed). LibreOffice is 10–80× slower than Typst and the largest image to run ([measurements](en/testing.md#benchmarks)). In order:
  1. ~~Compose starts the server alone; Gotenberg only with `docker/compose.libreoffice.yaml` (a second file rather than a profile, since a profile cannot also set the server's Gotenberg URL). The server counts fallbacks per W201 feature (`GET /v1/stats`).~~ Done.
  2. Typst subset, by fallback count: text wrap in table cells and headers, frames placed from the page, unequal columns that flow, floating VML shapes.
  3. Typst PDF for XLSX (print area, page setup, title rows, styles, sizes, page breaks): done, with formulas computed in the backend ([status](en/guide/pdf.md)); charts: done (column, bar, line, area, pie, doughnut, in all three formats); next, by fallback count: pictures, rotated text, data bars and colour scales. PPTX: done (slides, masters and layouts, placeholders, text styles, simple shapes, pictures, tables with their styles, groups); next, by fallback count: more preset shapes, SmartArt.
  4. Word reference PDFs for every fixture, fidelity scored in CI, gate G2 passed.
  5. Gotenberg out of the default stack and docs once fallbacks on real templates stay under 1%; the backend stays available as a plugin.
- [ ] Render speed. Measured on the 1,000-row table (9.8 ms a render): walking the IR 25%, the post-render repairs 44% (ID pass 13%, tree scan 27%, edits 2%), the rest 33% (writing the zip, media). Comment stripping costs nothing when a part has no comment. Folding the ID pass into the tree scan would save about 13–20%; profile the zip write and the tree scan before anything else.
- [ ] Microsoft Graph converter plugin; a Java REST client for PDF output.
- [ ] Java: publish the jar to Maven Central (needs a Sonatype namespace), a Spring Boot starter, GraalVM native image support.

## Release gates

The first public release waits on these checks on real templates (kept outside the repository).

| Gate | Passes when | Status |
|---|---|---|
| G1 — Run normalization | Tags are handled correctly on at least 9 of 10 real templates, including files with tracked changes and fields | Every tag found on the first batch; still needs templates authored in Word with tracked changes and fields |
| G2 — Fast path | At least 4 of 5 real templates give an acceptable PDF (no lost content, no broken table, at most one page off, correct Vietnamese) | Three templates match Word's page count, words and page breaks; more Word PDFs needed |
| G3 — Differentiation | At least two of linter/schema, structural loop scope, template → PDF without LibreOffice and Vietnamese localization are real on Vietnamese templates | Passed |
| G4 — Name | The name is free on crates.io, npm, PyPI and GitHub | Passed: held on all four |

## Open questions

| Question | Current thinking |
|---|---|
| Sustainability | Sponsorship, support and customization, or a hosted edition; never closed features ([ADR 0002](adr/0002-license-apache.md)) |
| Java | Settled: a JNI binding in process ([ADR 0008](adr/0008-java-binding-jni.md)); a REST client only for PDF output |
| Content controls (`w:sdt`) as an alternative way to mark tags | Not planned; they are passed through transparently today |
| Bundled fonts | Only fonts whose license allows redistribution (Carlito, Caladea, Liberation, Noto) |

## Risks

| Risk | Mitigation |
|---|---|
| OOXML is larger than any subset | Published subset, linter warnings, fixtures from real templates; LibreOffice fallback until ADR 0007's steps hold |
| Typst layout differs from Word | Fidelity scores against Word PDFs, automatic fallback |
| Typst API changes between versions | Only `bloomcast-typst` calls Typst; versions pinned together |
| Malicious templates (zip bombs, XXE) | Limits in [Design](en/DESIGN.md) §Safety limits; six fuzz targets |
| Few maintainers | Small scope per release, clear crate boundaries, good first issues |

## Later ideas

- Suggest tags from an already filled-in document and generate the template and schema.
- A Word add-in to insert tags and preview.
- Digital signature integration.
