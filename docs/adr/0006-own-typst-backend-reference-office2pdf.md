# ADR-0006: Write our own DOCX→Typst backend, referencing office2pdf's code

> Tiếng Việt: [../vi/adr/0006-own-typst-backend-reference-office2pdf.md](../vi/adr/0006-own-typst-backend-reference-office2pdf.md)

- Status: Accepted
- Date: 2026-12-12
- Supersedes: [ADR-0005](0005-fast-path-reuse-office2pdf.md) (office2pdf as a dependency)
- Keeps the direction of: [ADR-0004](0004-pluggable-converter.md) point 2 (write DOCX → intermediate model → Typst ourselves)

## Context
office2pdf (Apache-2.0) has already solved DOCX/XLSX/PPTX → PDF via Typst. Three ways of reusing it were considered:
1. Dependency: we cannot change it on our own terms, and it pulls in unneeded parts (XLSX/PPTX, CLI, a forked `docx-rs`, `umya-spreadsheet`…).
2. Vendoring (copying the code into the repo): changeable, but we carry someone else's entire codebase, hard to understand deeply, prone to architectural drift.
3. **Read the code to learn, and write our own following bloomcast's architecture.**

bloomcast needs a Typst backend tightly coupled to the linter (safe subset, W201) that we can freely change and extend later. Owning the code matters more than saving time up front.

## Decision
1. Write our own `typst` backend in `bloomcast-convert` (module `convert::typst`, split into its own crate if it grows):
   ```
   Rendered DOCX → bloomcast's ooxml crate → DocModel (safe subset only) → Typst source → typst crate → PDF
   ```
2. **Share the `ooxml` layer with core** instead of `docx-rs`. The linter and the converter use one feature detector → the linter's W201 matches exactly what the converter supports.
3. **DOCX only, safe subset only**; features outside the subset → the router sends the document to Gotenberg. Grow the subset fixture by fixture.
4. Call Typst directly (our own `World` implementation: fonts from `FontSet`, no file/network reads), pin `typst` + `typst-pdf` to the same version.
5. Read office2pdf's code as a reference for: mapping styles/numbering/tables/sections/headers-footers to Typst, building the `World`, font handling, the edge cases they hit (the limitations listed in their README). Record what we learn in `docs/13-office2pdf-notes.md` during M0.

## Code reference rules (licensing)
- Reading, learning ideas, rewriting in bloomcast's architecture: free.
- Copying a significant passage **verbatim** from an Apache-2.0/MIT project (office2pdf, docx-handlebars…): credit the source + keep the copyright/license notice at the top of that file.
- docxtpl (LGPL-2.1), Carbone (CCL): ideas only, **no code copying**.

## Consequences
- We own all the code, a consistent architecture, no dependence on another project's release cadence, lighter (no `docx-rs`, XLSX/PPTX).
- More work than a dependency/vendoring: an estimated **6–10 weeks** for the safe subset in `06-converters.md`, but much faster than working blind because a working reference exists.
- PDF fast path: **experimental in v0.2, stable in v0.3** (as in the original roadmap). v0.1 has only Gotenberg.
- office2pdf remains useful as a **comparison baseline** in the M0 spike and in visual tests: if it renders a template correctly and bloomcast does not → we know where to learn.
- We must track Typst API changes ourselves when upgrading.
