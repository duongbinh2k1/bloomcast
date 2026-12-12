# 01 — Vision & positioning

> Tiếng Việt: [vi/01-vision.md](vi/01-vision.md)

## Problem
Businesses need to generate documents in bulk from data: contracts, invoices, quotations, minutes, official letters, reports. The most common approach that business users can control themselves is to **author the template in Word**, while developers only send JSON data.

Current state:
- The good engines are all **open-core**: the core is free, but the features real users need (images, dynamic tables, HTML, xlsx, charts) are paid, or the license forbids running it as SaaS.
- Fully open libraries are locked to one language (Python, Java…) or lack features.
- PDF conversion depends on LibreOffice: heavy (~1 GB image), slow (seconds per document), and sometimes off from Word's formatting.
- The template author experience is poor: cryptic errors, no way to know which data to send.

## Positioning
> **A truly open-source Office template engine — full-featured, no paywall, one engine for every language, with a linter and schema for template authors.**

## Users
| Role | Needs |
|---|---|
| Template author (business, legal, accounting) | Author in Word, see immediately where the template is wrong, preview the result |
| Developer | A library embeddable in their stack, or a service called over REST; know exactly which JSON to send |
| DevOps | Lightweight image, horizontal scaling, stable under batch load |

## Differentiators
1. **Truly open**: Apache-2.0, every feature free, allowed to run as SaaS.
2. **One engine, everywhere**: Rust core → Node, Python, Java, browser (WASM), server.
3. **Template author experience**: a linter that points to the exact error location, JSON Schema generated from the template, preview.
4. **Transparent fidelity**: a public image-comparison test suite and a report of which features are supported.
5. **Vietnamese localization**: numbers spelled out in words, VND currency, dates, Vietnamese fonts, PDF/A, sample templates.
6. *(Later)* **AI-assisted template creation** from an already filled-in document.

## Scope
**In scope**
- Fill data into DOCX (v0), XLSX/PPTX (v1).
- Output DOCX and PDF (through a replaceable converter).
- Library + self-hosted service.

**Out of scope (at least until v1)**
- A dedicated WYSIWYG editor (users use Word).
- Writing a full docx→PDF layout engine ourselves (see ADR-0004).
- Digital signatures, approval workflows, e-sign (may integrate via plugins later).
- Reading/extracting data from documents.

## License
Apache-2.0 (see [ADR-0002](adr/0002-license-apache.md)).
