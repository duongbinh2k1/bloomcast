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
- Fixtures are written from scratch with made-up data. `src/document.xml` (plus optional `src/header1.xml`, `src/footer1.xml`, `src/comments.xml`) is the readable source; `cargo run -p docgen-core --example build_fixture -- fixtures/<case>` packs it into `template.docx`.
- `meta.toml` also sets engine options: `strict = true|false`, `strip_comments = true|false`.
- `cargo test -p docgen-core --test fixtures` renders every case, checks the output is deterministic, well-formed and free of tags, and compares **every part byte for byte** with `expected.docx`. `UPDATE_GOLDEN=1` rewrites the goldens: review the diff before committing. Normalized comparison (rsids stripped, attributes sorted) will be needed once goldens come from Word.
- `reference-word.pdf` is not there yet (no Word in CI); it arrives with the visual layer.
Case groups: variables, split runs, inline/paragraph/row/table loops, nested loops, if/else, Vietnamese formatters, images, headers/footers, merged table cells, numbered lists, Vietnamese diacritics, large files (1000+ rows).

## Test layers
| Layer | Checks |
|---|---|
| Unit | Parser, expressions, formatters (Vietnamese number→words has its own test table) |
| XML golden | Compare normalized `document.xml` (rsid removed, attributes sorted) with the golden |
| Validity | Re-open with the OOXML parser; validate against the OOXML schema; (optional CI) opens in headless LibreOffice without errors |
| Visual | PDF → PNG per page → compare with `reference-word.pdf` by pixel difference ratio + SSIM; threshold per case |
| Fuzz | `cargo fuzz` for the tag parser and zip/XML reading (untrusted input) |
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
