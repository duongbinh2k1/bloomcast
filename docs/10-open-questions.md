# 10 — Open questions & risks

> Tiếng Việt: [vi/10-open-questions.md](vi/10-open-questions.md)

## To decide
| # | Question | Options | Notes |
|---|---|---|---|
| Q1 | Project name | — | **`bloomcast`, `bloomcast-core`, `bloomcast-render` are taken on crates.io** (12/2026) → must rename before publishing. Also check npm, PyPI, GitHub |
| Q2 | First target market | Vietnam first / international right away | Affects formatter order. Docs are already bilingual: English is the source of truth, Vietnamese in `docs/vi/` (2026-12-12) |
| Q3 | Default delimiter | **Decided**: `{{ }}` (2026-12-12) | The user agreed to keep it after reviewing sample templates. Still configurable. ADR-0003 stands |
| Q4 | Sustainability model | Sponsorship / support services / hosted cloud | Does not affect the core license |
| Q5 | Java: WASM (Chicory/Endive) or REST client only | — | Chicory 1.0 → renamed Endive; AOT still experimental. Proposal: v1 REST client only, WASM later |
| Q6 | Syntax parser: library or hand-written | winnow / chumsky / hand-written | Good error messages first. Proposal: hand-written (small grammar, best control over error locations) |
| Q7 | PDF fast path: use office2pdf or write our own | **Decided**: write our own, referencing office2pdf's code | ADR-0006 |
| Q8 | Use `docx-rs` or our own OOXML layer | docx-rs / own on quick-xml | Proposal: **our own on quick-xml** for core — untouched parts must stay byte-identical so no formatting is lost; docx-rs builds a full model and easily drops unknown attributes |

## To verify (spikes)
- [x] Measured against office2pdf (Dec 2026, `08-testing-fidelity.md`): bloomcast's Typst backend scores higher on the real templates; merged cells, repeated headers and NUMPAGES are done. Still open: the safe subset grows with more real templates. Original item: settle the safe subset (measure office2pdf as reference): Vietnamese justify, merged cells (rowspan currently only warns), repeated table headers, NUMPAGES. Typst itself supports `rowspan/colspan`, `table.header(repeat: true)` and `counter(page).final()`.
- [ ] Whether the difference between Typst and Word on real templates is acceptable.
- [ ] Run normalization handles real Word templates (track changes, fields, content controls `w:sdt`).
- [ ] Content controls (`w:sdt`) — should they be supported as an alternative way to mark tags?
- [x] Microsoft Graph PDF conversion limits — recorded in `06-converters.md` §3 (no official quota; encrypted files rejected; reported timeouts).
- [ ] Licenses of bundled fonts (only fonts whose license allows redistribution).

## Risks
| Risk | Level | Mitigation |
|---|---|---|
| OOXML more complex than expected | High | Limit the subset, linter warnings, fixtures from real templates |
| Typst differs a lot from Word | Medium | LibreOffice as fallback, automatic router |
| Rust slows the early phase, few contributors | Medium | Good docs, "good first issue" issues, clear crate split |
| poi-tl/docxtpl are good enough for many people | Medium | Differentiate by multi-language + linter/schema + fast path |
| Not enough maintenance capacity | High | Small v0.1 scope, sponsorship/support model |
| Malicious templates (zip bomb, XXE) | High | Limits in `03-architecture.md` §Safety limits, fuzzing |
| Our own Typst backend costs more than expected | Medium | Safe subset only, grow it fixture by fixture; office2pdf as reference and comparison baseline; Gotenberg as fallback |
| Typst API changes between versions | Medium | Only the `convert::typst` module calls Typst; pin versions; see how office2pdf upgraded before upgrading |
| docx-handlebars (MIT, Rust+WASM) grows fast and takes the space | Low–Medium | Differentiate by linter/schema/scope/Vietnamese/server; consider reaching out to collaborate |

## Research log
### 2026-12-12 — desk research
- Rust DOCX template engines already exist: **docx-handlebars** (MIT, WASM) and **docxide-template** (MIT, variable substitution only). See `02-competitors.md`.
- **office2pdf** exists (Apache-2.0): DOCX/XLSX/PPTX → PDF via Typst, no LibreOffice → proposed ADR-0005, then decided to write our own and reference their code (ADR-0006).
- The `bloomcast*` names are taken on crates.io (Q1).
- Gotenberg 8.30.x, images 422–669 MiB. Chicory → Endive.
- Not verified: whether Typst has Vietnamese hyphenation patterns — **not important**, because Vietnamese is monosyllabic with space-separated syllables; justify only needs to stretch spaces, no word breaking.

### 2026-12-12 — reading office2pdf 0.11.1
- Full notes in `13-office2pdf-notes.md`. Key points: ~105k lines excluding tests; uses docx-rs but still scans raw XML a lot (supports Q8: our own `ooxml`); Typst markup escaping is a major bug source → bloomcast passes text as code-mode strings; the World never reads the disk + comemo eviction.

### 2026-12-12 — reading docx-handlebars 0.3.3
- Notes in `14-docx-handlebars-notes.md`. Key points: ~1,500 lines; merges runs by counting `{`/`}` over the whole file (bugs with a lone `{`, `delText`, silently dropping tab/br); renders handlebars directly over raw XML → table row loops need the `removeTableRow` hack; no zip limits, non-deterministic output. Supports bloomcast's differentiators (G3 still needs real templates).

## Spike results log
### 2026-12-12 — M0.1 batch 1: the user's sample templates
- General lessons in `15-template-survey.md`; specifics of the original files are kept out of the repo. About 8% of tags are split across runs, and the runs almost always differ in formatting → warning W103.
- All 3 ways of placing loops in tables that we saw are already covered by the scope rules in `04` §3.
- New: W103/W104, the `checkbox` formatter, an option to remove comments.
- G1 not checked yet (no track changes/fields) and G2 not run (no LibreOffice/Docker yet).
