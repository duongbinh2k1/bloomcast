# ADR-0005: Our own OOXML layer on quick-xml

**Status:** Accepted · **Date:** 2026-12-12

## Context
Bloomcast must never lose template formatting. Most of a template (styles, numbering, themes, settings, unknown extensions) is never touched by rendering, and whatever we do not understand must survive. Templates are also untrusted input: zip bombs, zip slip, XML entity attacks.

## Decision
`bloomcast-ooxml` reads and writes packages itself with `zip` and `quick-xml`:
- Untouched parts are written back **byte-identical**, in their original order, with `[Content_Types].xml` first and fixed timestamps (deterministic output).
- The engine edits only the XML it needs, as byte ranges and streamed events, never through a full object model.
- Safety limits are enforced while reading: file size, entry count, uncompressed size and ratio, unsafe paths, any `<!DOCTYPE`. OLE2 files (legacy `.doc`, encrypted documents) are reported as E006.
- The core, the linter and the Typst converter share this layer, so they see a document the same way.

## Consequences
- Formatting we do not model is kept by construction.
- We write OOXML details ourselves (relationships, content types, IDs) and test them with golden files.
- The reading code is fuzzed (`read_package`).

## Alternatives considered
- **docx-rs or a similar object model.** Convenient, but a full model drops what it does not know, and office2pdf still had to scan raw XML beside it.
