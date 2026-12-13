# 0007 — Typst as the only PDF backend; LibreOffice becomes optional, then goes

- Status: Proposed
- Date: 2026-12-13

## Context
[ADR 0004](0004-pdf-converters.md) kept LibreOffice (through Gotenberg) as the backend that is always there to fall back on. Measured on 2026-12-13 ([testing](../en/testing.md#benchmarks)), on the same 4-CPU machine:

| | Typst | LibreOffice |
|---|---|---|
| One-page document | ~630 PDF/s, p50 21 ms | ~9 PDF/s, p50 775 ms |
| 1,000-row table | ~13 PDF/s | ~1.3 PDF/s |
| Image | the server, 173 MB | Gotenberg, 1.7 GB more |

LibreOffice is 10–70 times slower, one conversion at a time per instance, and the largest thing to deploy, patch and scale. It is still needed today for three things: XLSX and PPTX to PDF (the Typst backend reads DOCX only), DOCX features outside the Typst subset (W201, `engine=auto` falls back), and as a second opinion while Typst's output has not been checked against Word on enough real templates (gate G2).

## Decision
The goal is a deployment with no LibreOffice at all. We get there in steps, each one shipped on its own:

1. **LibreOffice optional.** The server already runs without Gotenberg (`BLOOMCAST_FONT_DIR` only, `/healthz` then lists `typst` alone). Make that the documented default: Compose starts the server alone and Gotenberg only under a profile, for XLSX/PPTX PDFs and documents outside the subset. `engine=auto` keeps falling back when Gotenberg is configured.
2. **Close the DOCX gaps** that real templates hit, by how often they cause a fallback: text wrap in table cells and headers, frames placed from the page, unequal columns that flow, floating VML shapes. The server counts fallbacks per feature so the order comes from data.
3. **PDF from spreadsheets and presentations through Typst**: XLSX (print area, page setup, repeated title rows, cell styles, column widths and row heights, page breaks) and PPTX (slides are absolute layouts, which suit Typst's `place`). Same rules as the DOCX backend: published subset, W201 for what is outside it, golden PDFs.
4. **Check fidelity against Word**: Word-printed reference PDFs for every fixture, and the fidelity report scored in CI; gate G2 passed on real templates.
5. **Remove LibreOffice** from the default stack and the docs once steps 2–4 hold and fallbacks on real templates stay under 1%. The Gotenberg backend stays available as a plugin behind the `Converter` trait for users who need it, outside the default image and Compose file.

## Consequences
- One process, one image, no subprocesses or HTTP hop for PDF; throughput scales with CPUs.
- We own all PDF layout for three formats, a large and permanent workload: Word features keep arriving in real templates.
- Until step 5, two backends must be tested and their fonts kept in step.
- Documents outside the subset fail (`422 UNSUPPORTED_BY_ENGINE`) instead of converting slowly, unless a user adds the LibreOffice plugin back.

## Alternatives considered
- **Keep LibreOffice as the permanent fallback (ADR 0004 as it is).** Safest for odd documents, but keeps the slow path, the large image and a second stack to operate.
- **Remove LibreOffice now.** XLSX and PPTX would lose PDF output and documents outside the subset would fail before the gaps are measured.
- **A commercial converter or Microsoft Graph instead.** Closest to Word, but not open source, needs accounts or licenses, and sends documents elsewhere; it can stay an optional plugin.
- **Our own layout engine without Typst.** Ruled out in ADR 0004 and still out of scope.
