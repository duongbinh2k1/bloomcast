# ADR-0004: No layout engine of our own; replaceable converters + Typst fast path

> Tiếng Việt: [../vi/adr/0004-pluggable-converter.md](../vi/adr/0004-pluggable-converter.md)

- Status: Accepted
- Date: 2026-12-12

## Context
LibreOffice is heavy (~1 GB image), slow (seconds per document), each instance works sequentially, and it sometimes differs from Word. Writing a full docx→PDF means rewriting Word's layout engine (shaping, line breaking, tables, pagination, fields…) — far too large. Input is authored by users in Word, so we cannot control which features they use.

## Decision
1. PDF goes through the `Converter` trait; backends: LibreOffice/Gotenberg (initial default), Typst (fast path), Microsoft Graph and commercial ones (plugins).
2. Write our own **DOCX reading → intermediate model → Typst** for a clearly defined *safe subset*; use Typst for layout.
3. The linter decides whether a template is within the subset → the router picks the backend.

## Consequences
- Most business documents can become PDF quickly and cheaply, without LibreOffice.
- PDF via Typst is not pixel-identical to Word → visual tests and a published subset are needed.
- The Gotenberg image + fonts must still be maintained for the fallback path.
