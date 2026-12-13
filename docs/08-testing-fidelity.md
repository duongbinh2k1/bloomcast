# 08 — Testing & fidelity

> Tiếng Việt: [vi/08-testing-fidelity.md](vi/08-testing-fidelity.md)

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
- Fixtures are written from scratch with made-up data. `src/document.xml` (plus optional `src/header1.xml`, `src/footer1.xml`, `src/comments.xml`, `src/numbering.xml`, and images in `src/media/` linked as `rIdMedia1`…) is the readable source; `cargo run -p docgen-core --example build_fixture -- fixtures/<case>` packs it into `template.docx`.
- `meta.toml` has `description` and `features` (checked by a test) and sets engine options: `strict = true|false`, `strip_comments = true|false`. A fixture must render without warnings.
- `cargo test -p docgen-core --test fixtures` renders every case, checks the output is deterministic (byte-identical twice), well-formed and free of tags, and compares every part with `expected.docx`: XML parts **normalized** (`rsid*` attributes dropped, attributes sorted), other parts byte for byte. Failures list each case and part with the first difference.
- Updating goldens: `UPDATE_GOLDEN=1 cargo test -p docgen-core --test fixtures` rewrites only the cases whose output changed and prints them (`updated golden: <case> (<part> differs …)`); review `git diff --stat fixtures/` and the listed parts before committing.
- Current cases: `invoice-basic` (variables, split runs, row/paragraph loops, header/footer), `nested-loops-conditions`, `repeated-ids-empty-loops`, `comments-stripped`, `formatters-vi`, `images` (text tag, header, loop, alt-text swap), `table-loops-merged-cells` (two-row items, vMerge/gridSpan, row condition, table inside a paragraph loop), `lists-vietnamese-text` (numbered + bullet loops, NFD → NFC, rsid/proofErr split tag, footer with fields), `large-table` (1000 rows), `page-breaks` (`{{pagebreak}}` opening each letter of a loop, and mid-paragraph), `section-loop` (`scope="section"` repeating a landscape section; a hidden condition keeps its marker's section break).
- `reference-word.pdf` is not there yet (no Word in CI); it arrives with the visual layer.
Case groups: variables, split runs, inline/paragraph/row/table loops, nested loops, if/else, Vietnamese formatters, images, headers/footers, merged table cells, numbered lists, Vietnamese diacritics, large files (1000+ rows).

## Test layers
| Layer | Checks |
|---|---|
| Unit | Parser, expressions, formatters (Vietnamese number→words has its own test table) |
| XML golden | Compare normalized `document.xml` (rsid removed, attributes sorted) with the golden |
| Validity | Re-open with the OOXML parser; validate against the OOXML schema; (optional CI) opens in headless LibreOffice without errors |
| Visual | PDF → PNG per page → compare with `reference-word.pdf` by pixel difference ratio + SSIM; threshold per case |
| Fuzz | `cargo fuzz` for the tag parser, zip/XML reading and EMF/WMF conversion (untrusted input); `docker/fuzz.sh` runs all targets in a container (no rustup needed) |
| Property | Render with random data matching the schema → always a valid file |
| Determinism | Render the same input twice → byte-identical output (IDs, zip entry order, timestamps) |

## Fidelity report
CI produces a table: case × backend (typst / libreoffice) → difference score, diff images. Published on the docs site so users know exactly how well each feature renders.

## Benchmarks
| Metric | Initial target (estimate, to be measured) |
|---|---|
| compile a 5-page contract | < 20 ms |
| render (cached IR) | < 5 ms |
| Typst → PDF | < 100 ms |
| LibreOffice → PDF | 0.5–3 s (reference) |
| Memory to render 1000 rows | < 100 MB |
Uses `criterion`; runs in CI to catch regressions.
