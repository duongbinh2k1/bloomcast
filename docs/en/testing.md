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

Measured 2026-12-13 (engine and bindings on an Apple M1 Pro; server in a 4-CPU, 6 GB podman VM, `ab`, no failed requests):

| What | Small one-page document | 1,000-row table |
|---|---|---|
| compile | 0.3 ms | 0.15 ms |
| render (compiled template) | 0.18 ms | 7.8 ms |
| Typst → PDF, in process | 1.4 ms | 160 ms |
| Server, DOCX out | ~2,100 req/s, p50 6 ms | ~154 req/s, p50 51 ms |
| Server, PDF through Typst | ~630 req/s, p50 21 ms | ~13 req/s, p50 226 ms |
| Server, PDF through LibreOffice | ~9 req/s, p50 775 ms | ~1.3 req/s, p50 2.9 s |

The Node and Python bindings render as fast as Rust (same code; the call costs microseconds), and run renders in parallel (`renderAsync`; Python releases the GIL). Server numbers include HTTP, JSON and base64; each request is rendered, nothing is cached but the compiled template.
