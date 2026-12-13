# 11 — Feasibility assessment (12/2026)

> Tiếng Việt: [vi/11-feasibility.md](vi/11-feasibility.md)

> Based on desk research on 2026-12-12 (`02-competitors.md`, `10-open-questions.md`). No spike on real templates yet → all estimates are **preliminary** and must be revisited after M0.

## Conclusion
**Feasible — worth doing, with conditions.** The biggest technical risk (DOCX→PDF without LibreOffice) is greatly reduced thanks to office2pdf. The remaining risks are mainly **resources** and **market differentiation**, not technology. Proceed if the M0 spike passes the gates at the end of this file.

## 1. Technical feasibility
| Component | Difficulty | Precedent? | Assessment |
|---|---|---|---|
| Byte-preserving OOXML read/write | Medium | Yes (docxtemplater, docxtpl, docx-handlebars) | Feasible with `zip` + `quick-xml`. Must be our own, not a full model like docx-rs (see Q8) |
| Run normalization | High | Yes, several approaches | Hardest part of core, but the algorithm is clear (`05-rendering-engine.md`). The risk is real templates: fields, `w:sdt`, track changes → need real fixtures early |
| Tag + expression parser | Low–Medium | Yes | Small grammar, hand-writable in ~1–2 weeks |
| Block scope (inline/paragraph/row/table) | High | Partly (docxtemplater yes, docx-handlebars no) | This is the **main differentiator**; needs many edge-case tests |
| Regenerating IDs, images, relationships | Medium | Yes | Many small details, already listed in the pitfalls table |
| Linter + JSON Schema | Medium | No open competitor does it well | Feasible since we already have the tag tree; type inference needs careful design |
| Vietnamese formatters (number→words, money, dates) | Low | Yes | Small job, high value for Vietnamese users |
| PDF fast path | ~~Very high~~ → Medium | **office2pdf** (reference, ADR-0006) | Still our own code, but with a working reference. office2pdf is ~105k lines after 10 months (DOCX parser ~20k, render ~43k) → we only do the safe subset (~8–15k lines estimated). 6–10 weeks is tight, no slack. See `13-office2pdf-notes.md` |
| PDF fallback (Gotenberg) | Low | Yes | HTTP client + Docker image + fonts |
| Node/Python bindings | Medium | napi-rs, PyO3 are mature | The effort is multi-platform CI builds, not code |
| WASM | Low–Medium | docx-handlebars and office2pdf both build it | Pure core with no I/O → easy |
| Java | Medium–High | Chicory/Endive AOT still experimental | Postponed; v1 uses a REST client |

## 2. Market feasibility
- **The market is real**: docxtemplater sells modules at €500/year, Carbone forbids SaaS on the free edition → users are paying or accepting limits for exactly this problem.
- **More crowded than first assumed**: Rust core + Handlebars + WASM is no longer unique (docx-handlebars). The differentiation must focus on:
  1. Linter + JSON Schema + errors with exact locations (nobody does this well).
  2. Clear scope rules, publicly specified.
  3. All-in-one: template → DOCX → PDF without LibreOffice, one binary/one lightweight image.
  4. Vietnamese localization — a niche market, but with no serious competitor.
- **Proposal for Q2**: go **Vietnam first** (Vietnamese docs in `docs/vi/`, Vietnamese sample templates, Vietnamese formatters) to get real users early; code/API and the source docs are in English, ready to go international later.

## 3. Resource feasibility (rough estimate, one experienced Rust dev, full time)
| Milestone | Estimate | Notes |
|---|---|---|
| M0 spike | 2 weeks | Collect real templates, run competitors + office2pdf + Gotenberg, run normalization spike |
| v0.1 | 10–14 weeks | See `12-development-plan.md` |
| v0.2 | 14–20 weeks | Full linter, template management, Python/WASM, visual tests, **our own Typst backend** (6–10 weeks of it) |
| v0.3 | 6–8 weeks | Stable router, batch, sub-templates |
| v1.0 | 4–6 months | XLSX/PPTX is the big chunk |

Part time (~50%) → double it. This is the biggest risk: **whether the project survives depends on keeping v0.1 small** and getting real users early.

## 4. Legal feasibility
- Apache-2.0 is compatible with every planned dependency (office2pdf Apache-2.0, typst Apache-2.0, quick-xml/zip MIT, Gotenberg MIT called over HTTP).
- Fonts: bundle only fonts whose license allows redistribution (Carlito, Caladea, Liberation, Noto, Be Vietnam Pro…). Do not bundle Times New Roman/Arial/Calibri.
- Name: `bloomcast` is taken on crates.io → **must rename before publishing** (Q1).

## 5. Decision gates after M0 (go / no-go)
| Gate | Passes when | If it fails |
|---|---|---|
| G1 — Run normalization | The spike handles tags correctly on ≥ 9/10 real templates (including files with track changes, fields) | Narrow down: require "clean" templates, clear linter errors; continue anyway |
| G2 — Fast path | ≥ 4/5 real templates produce acceptable PDFs through office2pdf (no lost content, no broken tables, ≤ 1 page off, correct Vietnamese) → proves the DOCX→Typst direction | Still build the Typst backend but with a narrower subset; Gotenberg stays the main path longer |
| G3 — Differentiation | Trying competitors confirms at least 2 of the 4 differentiators in §2 are real on Vietnamese templates | Consider contributing to docx-handlebars instead of building a separate engine |
| G4 — Name | A free name on crates.io + npm + PyPI + GitHub org | Do not publish yet; coding can continue |

G3 is the "should this be its own project" gate — it needs an honest answer.
