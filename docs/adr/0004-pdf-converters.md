# ADR-0004: No layout engine of our own: pluggable PDF converters, with an in-house Typst fast path

**Status:** Accepted · **Date:** 2026-12-12

## Context
Templates are written by users in Word, so we cannot control which features they use. LibreOffice converts almost anything, but it is heavy (an image of about 1 GB), slow (seconds per document, one at a time per instance) and sometimes lays a page out differently from Word. Writing a complete DOCX → PDF engine means rewriting Word's layout (shaping, line breaking, tables, pagination, fields): far too large, and not what Bloomcast is for.

[office2pdf](https://github.com/developer0hye/office2pdf) (Apache-2.0, pure Rust) already turns DOCX into PDF through Typst. Reading it showed about 105k lines built issue by issue, on a forked `docx-rs` plus many raw XML scans.

## Decision
1. PDF output goes through a `Converter` trait (`bloomcast-convert`). Backends: LibreOffice through Gotenberg (always available as the fallback), the Typst fast path, and later Microsoft Graph or commercial converters as plugins. Commercial software is never bundled.
2. The fast path is **written in-house** (`bloomcast-typst`): rendered DOCX → Bloomcast's `ooxml` crate → a style-resolved document model → Typst source → the `typst` crate → PDF. It covers a published **safe subset** of Word and grows fixture by fixture.
3. office2pdf is a **reference and a comparison baseline**, not a dependency or a vendored copy. Copying a substantial passage verbatim from an Apache-2.0/MIT project requires crediting it and keeping its notice at the top of the file. Code from LGPL (docxtpl) or CCL (Carbone) projects is never copied.
4. The router decides per document: `engine=auto` converts with Typst in strict mode and falls back to the next backend when Typst reports the document outside its subset (`ConvertError::Unsupported`). The linter reports those features as W201, using the same detection as the converter.
5. `bloomcast-core` does not depend on Typst, so the WASM build stays small.

## Consequences
- Most business documents become PDF in milliseconds without LibreOffice; the rest still convert.
- Typst output is not pixel-identical to Word, so visual tests (`bloomcast-fidelity`) and a public subset list are required.
- We own all the code and track Typst API changes ourselves (versions pinned together).
- The Gotenberg image and its fonts must still be maintained.

## Alternatives considered
- **LibreOffice only.** Simplest, but throughput is about 12 small PDFs per second per 4 CPUs.
- **office2pdf as a dependency.** Fastest start, but we could not change it on our terms, it pulls in XLSX/PPTX and a forked `docx-rs`, and its feature detection would not match our linter. (Proposed during the first spike, then dropped.)
- **Vendoring office2pdf.** Changeable, but means carrying a large codebase we did not design.
- **Our own full layout engine.** Out of scope.
