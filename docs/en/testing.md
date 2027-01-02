# Testing and fidelity

Goal: **the filled file looks as if the author had typed into the template by hand; the PDF looks as it does when opened in Word.**

## Fixtures
```
fixtures/<case-name>/
├─ template.docx
├─ data.json
├─ expected.docx         (golden, generated once then reviewed by hand)
├─ reference-word.pdf    (printed from Microsoft Word — the PDF baseline)
└─ meta.toml             (description, features used, difference thresholds)
```
Current layout and tools:
- Fixtures are written from scratch with made-up data. `src/document.xml` (plus optional `src/header1.xml`, `src/footer1.xml`, `src/comments.xml`, `src/numbering.xml`, and images in `src/media/` linked as `rIdMedia1`…) is the readable source; `cargo run -p bloomcast-core --example build_fixture -- fixtures/<case>` packs it into `template.docx`.
- `meta.toml` has `description` and `features` (checked by a test) and sets engine options: `strict = true|false`, `strip_comments = true|false`. A fixture must render without warnings.
- `cargo test -p bloomcast-core --test fixtures` renders every case, checks the output is deterministic (byte-identical twice), well-formed and free of tags, and compares every part with `expected.docx`: XML parts **normalized** (`rsid*` attributes dropped, attributes sorted), other parts byte for byte. Failures list each case and part with the first difference.
- Updating goldens: `UPDATE_GOLDEN=1 cargo test -p bloomcast-core --test fixtures` rewrites only the cases whose output changed and prints them (`updated golden: <case> (<part> differs …)`); review `git diff --stat fixtures/` and the listed parts before committing.
- Current cases: `invoice-basic` (variables, split runs, row/paragraph loops, header/footer), `nested-loops-conditions`, `repeated-ids-empty-loops`, `comments-stripped`, `formatters-vi`, `images` (text tag, header, loop, alt-text swap), `table-loops-merged-cells` (two-row items, vMerge/gridSpan, row condition, table inside a paragraph loop), `lists-vietnamese-text` (numbered + bullet loops, NFD → NFC, rsid/proofErr split tag, footer with fields), `large-table` (1000 rows), `page-breaks` (`{{pagebreak}}` opening each letter of a loop, and mid-paragraph), `section-loop` (`scope="section"` repeating a landscape section; a hidden condition keeps its marker's section break), `rich-text` (`{{~…}}` inside a sentence, alone in a paragraph, per loop item and in a table cell: formatting, links, nested lists, headings, a table in a cell), `qr-barcode` (QR with a width and level H, Code 128 with a height, barcodes per row of a table loop), `arithmetic` (line totals with a discount fallback, aggregates, VAT and total with `money`/`words`, a condition on a computed total), `spreadsheet-report` (an XLSX template written by hand under `src/package/`: row loop with typed numbers and per-row formulas, growing `SUM`, merges, conditional format, print area and defined name on a quoted sheet name), `presentation-slides` (a PPTX template written by hand: a tag split over two runs, a slide repeated per item with a table row loop and an alt-text picture on each copy, slides kept and removed by conditions).
- `reference-word.pdf` is not there yet (no Word in CI): the visual layer (§Fidelity report) uses it when present and otherwise compares Typst with LibreOffice.
Case groups: variables, split runs, inline/paragraph/row/table loops, nested loops, if/else, Vietnamese formatters, images, headers/footers, merged table cells, numbered lists, Vietnamese diacritics, large files (1000+ rows).

## Test layers
| Layer | Checks |
|---|---|
| Unit | Parser, expressions, formatters (Vietnamese number→words has its own test table) |
| XML golden | Compare normalized `document.xml` (rsid removed, attributes sorted) with the golden |
| Validity | Re-open with the OOXML parser; validate against the OOXML schema; (optional CI) opens in headless LibreOffice without errors |
| Visual | PDF → pages rasterized in process → layout score (ink density SSIM), pixel SSIM and ink difference against `reference-word.pdf`; threshold per case (`bloomcast-fidelity`, §Fidelity report) |
| Fuzz | `cargo fuzz` for the tag parser, zip/XML reading and EMF/WMF conversion (untrusted input); `docker/fuzz.sh` runs all targets in a container (no rustup needed) |
| Property | Render with random data matching the schema → always a valid file |
| Determinism | Render the same input twice → byte-identical output (IDs, zip entry order, timestamps) |

## Fidelity report
`crates/fidelity` (`bloomcast-fidelity`) rasterizes PDFs in process with hayro (pure Rust, the version Typst already uses: no poppler or other system tool) and scores a candidate PDF against a reference page by page, on **ink only** (pixels darker than 200), since white paper would make any two pages look alike:
- **layout**: SSIM of ink density in ~3 mm cells. The same lines, tables and breaks in the same places score high even in another font; moved lines, a misplaced block or a page break elsewhere do not. This is the score thresholds use.
- **ssim**: pixel-level SSIM over 8×8 blocks with ink (another font scores low).
- **ink differing**: share of inked pixels that differ.
- A page missing on either side scores 0, so a page count off by one shows.

Commands (pages at 50 dpi by default):
- `cargo run --release -p bloomcast-fidelity -- compare reference.pdf candidate.pdf [--diffs DIR]` — any two PDFs, e.g. a Word PDF of a private template (kept outside the repo) against Bloomcast's. Diff images: gray = ink in both, red = only in the reference (missing), blue = only in the candidate (extra).
- `cargo run --release -p bloomcast-fidelity -- report --fonts DIR [--gotenberg http://localhost:3000] [--out target/fidelity] [--check]` — converts every fixture's `expected.docx` with Typst (strict, else best effort with a note) and LibreOffice, scores each against `reference-word.pdf` when the fixture has one, else Typst against LibreOffice, and writes `report.md`, `report.json`, the PDFs and diff images. `--check` fails when a backend scores below the fixture's `visual_min_layout = 0.85` (in `meta.toml`) against its Word reference.

First results (Dec 2026):
- Fixtures, Typst against LibreOffice: layout 0.06–0.75. Both backends draw the same content and table structure; most of the gap is that the fixtures have no `styles.xml`, so each backend picks its own default font and line spacing and lines drift down the page. Only Word PDFs can say which default is right — the next step is `reference-word.pdf` for each fixture.
- Three real templates against their Word 2016 PDFs: page counts match for both backends; layout LibreOffice 0.68–0.72, Typst 0.55–0.66. The worst pages pointed at concrete Typst issues: a date and signature block centred after a large first-line indent (Typst ignored the indent on centred text) and a blank line kept after a page break that Word does not lay out. Then a right-aligned table wider than the margins, row minimum heights and widow control when unset. Then line breaking: Word fills one line at a time and keeps `a/b` whole, and the pen after wrapped text before a tab was measured wrongly. With these fixed, every page holds the same words as in Word, line baselines are within 2–3 pt of Word on all pages but one, Typst is at 0.67–0.75 (LibreOffice 0.68–0.72) and its worst page went from 0.01 to 0.51; on line-by-line character counts Typst matches Word on 305 of 319 lines, LibreOffice on 299. Compare line positions by baseline (`yMax`), not glyph tops: Word's fonts and their stand-ins declare different ascents, which looks like a 3 pt shift that is not there.
- Against office2pdf 0.11.1 (run once outside the repo, Dec 2026, same font folder; it also reads the macOS system fonts, which helps it): on the same three templates against Word, layout office2pdf 0.27–0.57 vs Bloomcast's Typst backend 0.67–0.75 and LibreOffice 0.68–0.72; line-by-line character counts match Word on 283 of 319 lines (Typst 305, LibreOffice 299). Page counts match for all three. office2pdf's misses are table rows moving to another page and signature blocks laid out differently. All 13 fixtures convert with all three backends, and with Bloomcast's in strict mode (no fallback); no Word PDFs exist for the fixtures yet, so they are not scored. Time per document (warm fonts): Bloomcast's Typst 15–50 ms, office2pdf 0.2–0.6 s (each run here included loading its fonts).
- `large-table`: Typst 17 pages, LibreOffice 21 (line height again).

The report is not in CI yet: it needs Gotenberg and Word references to be meaningful. The library and the CLI are tested in `cargo test` (fonts from `typst-assets`).

Goal: CI produces this table (case × backend → score, diff images) and the docs site publishes it, so users know exactly how well each feature renders.

## Benchmarks

`criterion` benchmarks on the golden fixtures:

```bash
cargo bench -p bloomcast-core --bench render       # compile and render, per fixture
cargo bench -p bloomcast-typst --bench pdf         # rendered DOCX → PDF through Typst
cargo bench -p bloomcast-core --bench render -- --save-baseline main   # before a change
cargo bench -p bloomcast-core --bench render -- --baseline main        # after it
```

CI only builds them (`cargo clippy --all-targets`): shared runners vary too much for timings to gate a merge, so compare against a saved baseline on one machine before merging a change to the renderer or the Typst backend.

Measured 2026-12-17 (engine on an Apple M1 Pro; server built from source and run in a 4-CPU, 6 GB podman VM with Gotenberg beside it as in `docker/compose.libreoffice.yaml`; `ab` with 8 requests at a time, the same request repeated for 20 s, or 40 s through LibreOffice; no failed requests; compile and render measured 2026-12-13):

| What | Small one-page document | 1,000-row table |
|---|---|---|
| compile | 0.3 ms | 0.15 ms |
| render (compiled template) | 0.18 ms | 7.8 ms |
| Typst → PDF, in process | 4.6 ms | 199 ms |
| Server, DOCX out | ~870–1,020 req/s, p50 3 ms | ~250 req/s, p50 31 ms |
| Server, PDF through Typst | ~560 req/s, p50 13 ms | ~18 req/s, p50 390 ms |
| Server, PDF through LibreOffice | ~26 req/s, p50 235 ms | ~1.6 req/s, p50 4.8 s |

PDF of every format, same run. "In process" is `topdf --repeat 20` on the rendered file (warm fonts); the chart files are sample files made with python-pptx and XlsxWriter, not kept in the repo.

| Input | Typst, in process | Server through Typst (req/s, p50, p95) | Server through LibreOffice (req/s, p50, p95) | Typst faster |
|---|---|---|---|---|
| Invoice, DOCX, 1 page (`invoice-basic`) | 4.6 ms | 561, 13 ms, 22 ms | 26.2, 235 ms, 632 ms | ×21 |
| 1,000-row table, DOCX, 17 pages (`large-table`) | 199 ms | 18.4, 390 ms, 590 ms | 1.6, 4.8 s, 5.3 s | ×11 |
| Report, XLSX, 1 page (`spreadsheet-report`) | 2.8 ms | 532, 14 ms, 21 ms | 23.3, 287 ms, 625 ms | ×23 |
| Slides, PPTX, 5 slides (`presentation-slides`) | 2.9 ms | 442, 17 ms, 25 ms | 17.9, 381 ms, 752 ms | ×25 |
| 3 charts in a DOCX, 2 pages | 3.0 ms | 485, 15 ms, 25 ms | 6.1, 1.2 s, 1.7 s | ×79 |
| 3 charts on a sheet, XLSX, 2 pages | 6.0 ms | 772, 9 ms, 14 ms | 10.8, 594 ms, 2.0 s | ×72 |
| 8 charts, PPTX, 8 slides | 7.8 ms | 267, 29 ms, 40 ms | 3.6, 2.1 s, 2.7 s | ×74 |

Through Typst the server is bound by its CPUs (one conversion per CPU); LibreOffice runs one conversion at a time per Gotenberg instance and is slowest on charts.

**Measuring from macOS.** On a Mac, `ab` against `localhost:8080` goes through podman's port forwarding (gvproxy), which caps throughput and adds stalls: single requests of 1–13 s and connection resets above ~64 connections, that never happen inside the VM. The figures above come that way, so they understate the server; for the server's own numbers run `ab` from a container on the same network (`podman run --rm --network <net> -v $PWD/bench:/b httpd:2.4-alpine ab …`).

**Allocator and memory** (2026-12-18, same VM, `ab` inside the podman network, alpha.5 with glibc's allocator against `main` with mimalloc; one run each, so a few percent is noise):

| What | glibc (0.1.0-alpha.5) | mimalloc | mimalloc, `MIMALLOC_PURGE_DELAY=0` |
|---|---|---|---|
| Invoice → DOCX, 64 clients | 6,180 req/s | 6,400 req/s | 7,020 req/s |
| Invoice → PDF (Typst), 16 clients | 1,120 req/s, p50 14 ms | 1,230 req/s, p50 13 ms | 1,230 req/s, p50 13 ms |
| XLSX → PDF (Typst), 16 clients | 909 req/s | 1,030 req/s | 757 req/s |
| PPTX → PDF (Typst), 16 clients | 722 req/s | 834 req/s | 797 req/s |
| 1,000-row table → DOCX, 16 clients | 388 req/s | 472 req/s | 383 req/s |
| 1,000-row table → PDF (Typst), 4 clients | 19.7 req/s, p50 172 ms | 26.6 req/s, p50 133 ms | 21.1 req/s, p50 173 ms |
| Memory kept after these runs | 1,822 MB | 1,025 MB | 338 MB |

- A 1,000-row table takes about 240 MB while Typst lays it out (one at a time, 140 ms each); the server lays out at most one PDF per CPU, so peaks grow with CPUs. Typst's memo cache keeps a document's layout for the next 8 conversions (`EVICT_AGE` in `crates/typst`), after which the memory is free.
- glibc kept freed memory for good: after large tables, 2,000 more small PDFs still left 585 MB. With mimalloc it goes back to the system as work continues (211 MB after the same small PDFs), and the server is faster on every case, so the server uses mimalloc since 0.1.0-alpha.6.
- Where memory is tight (a container limited to 1 GB or less), set `MIMALLOC_PURGE_DELAY=0`: memory is returned at once (145–340 MB after large tables), for 10–20% less throughput on large documents.

**mimalloc 0.1.52 against 3.7.3** (2027-01-02, same VM and method, 6 s per case, mean of three alternating runs; the crates bundle mimalloc 3.3.2 and 3.7.3):

| What | 0.1.52 (in use) | 3.7.3 |
|---|---|---|
| 1,000-row table → PDF (Typst), 4 clients | 27.8 req/s | 29.6 req/s |
| Peak memory | 1,203 MB | 1,013 MB |
| Memory kept after 2,000 small PDFs | 475 MB | 820 MB |
| Memory kept after 10,000 more | 411 MB | 701 MB |

- Small PDFs run at the same speed (within 2%). With `MIMALLOC_PURGE_DELAY=0` (two runs each), 3.7.3 prints the large table 19% faster with a lower peak (558 MB against 752 MB), but invoices are 13% slower as PDF and 16% slower as DOCX.
- The server stays on 0.1.52, since returning memory is why it uses mimalloc. Dependabot skips 3.7.3 only; measure the next version the same way.

The Node and Python bindings render as fast as Rust (same code; the call costs microseconds), and run renders in parallel (`renderAsync`; Python releases the GIL). Server numbers include HTTP, JSON and base64; each request is rendered, nothing is cached but the compiled template.
