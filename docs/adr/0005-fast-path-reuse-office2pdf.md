# ADR-0005: Reuse office2pdf for the PDF fast path instead of writing DOCX→Typst ourselves

> Tiếng Việt: [../vi/adr/0005-fast-path-reuse-office2pdf.md](../vi/adr/0005-fast-path-reuse-office2pdf.md)

- Status: **Proposed** — pending the M0 spike (move to "Accepted" or "Rejected" after the spike)
- Date: 2026-12-12
- Related: supplements [ADR-0004](0004-pluggable-converter.md) point 2 (does not replace points 1 and 3)

## Context
ADR-0004 planned to write "DOCX reading → intermediate model → Typst code generation" ourselves for a safe subset. Research in 12/2026 found **office2pdf** (Apache-2.0, pure Rust), which already does exactly this, and more:
- DOCX/XLSX/PPTX → PDF via Typst 0.15, without LibreOffice/Chromium/Docker.
- Supports paragraphs, inline formatting, tables (including floating tables), inline text boxes, images, shapes, nested lists, headers/footers, page setup, sections; PDF/A-2b; WASM builds.
- Published limitations: rowspan only warns, no per-run language tags, hyphenation off by default, vertical alignment "both" falls back to top…
- Frequent releases (21 from 02/2026 to 11/2026), but still pre-1.0 and apparently mostly one maintainer.

Rewriting this part would cost an estimated several months and fully duplicate a project with the same license.

## Decision (proposed)
1. The `typst` backend of `bloomcast-convert` is a **thin adapter wrapping office2pdf** (crate dependency, not a fork) — provided the spike meets the thresholds.
2. bloomcast's linter still determines the "safe subset" itself (W201), but **the subset is defined by office2pdf's actual capabilities**, measured with bloomcast's fixture suite.
3. Bugs/gaps found → file issues/PRs upstream first; fork only if upstream declines and it blocks a milestone.
4. office2pdf does not go into `bloomcast-core` — core still has no Typst dependency, keeping WASM small.

## Spike acceptance criteria
- ≥ 4/5 real templates (contract, invoice, quotation, minutes, official letter) produce an "acceptable" PDF next to the one printed from Word: no lost content, no broken tables, page count off by ≤ 1.
- Vietnamese diacritics render correctly (NFC/NFD, stacked marks) with bundled fonts.
- Conversion time ≤ 300 ms per 5-page document on a dev machine.
- Vertical cell merges: if unsupported → listed as outside the subset, not blocking.

## Consequences
- The PDF fast path could move from v0.3 to **v0.2 (experimental)**.
- Dependence on an external project's release cadence and longevity → pin versions, keep our own regression fixtures, LibreOffice remains the default fallback.
- office2pdf's bus factor is low → if the project stops, bloomcast may have to maintain a fork (acceptable, same Apache-2.0).
- If the spike fails: return to ADR-0004's approach (write DOCX→Typst ourselves for a narrow subset), possibly reusing what we learned from office2pdf.
