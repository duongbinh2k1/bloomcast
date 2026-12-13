# Why Bloomcast, and how it compares

> Tiếng Việt: [../vi/comparison.md](../vi/comparison.md)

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

> Pricing/license information was checked roughly on the web on 2026-12-12 (sources at the end). **Re-check before publishing** — prices and licenses change often.

## 1. Open-core engines (direct competitors)
| Product | Platform | Model | Weakness for users |
|---|---|---|---|
| Carbone | Node + LibreOffice | Community Edition under its own CCL license (not OSI): may be embedded in a "value-added" product, but **offering it as a document generation service is forbidden**; Enterprise features are disabled without a license | No SaaS, important features locked |
| docxtemplater | JS (Node/browser) | Open-source core; images, HTML, tables, xlsx, slides… are paid modules: **€500/module/year**, PRO bundle €1,250/year (4 modules), Enterprise €3,000/year | Expensive, locked to JS. A free fork of the image module exists but lacks features |

## 2. Open but narrow libraries
| Product | Platform | License | Notes |
|---|---|---|---|
| docxtpl (python-docx-template) | Python, Jinja2 | LGPL-2.1 | Fairly complete (RichText, subdoc, RTL); 0.20.0 (12/2024) added a template+JSON CLI. Python only, no service. A rewrite fork `docxtpl-ng` exists (MIT, alpha) |
| poi-tl | Java (Apache POI) | Apache-2.0 | Strong in the Java world (images, tables, charts), 1.12.x — the main competitor if we target Java devs |
| **docx-handlebars** | **Rust** (WASM, npm, Deno) | MIT | **Closest technically**: Rust + Handlebars syntax + WASM, merges tags split across runs. But small: one maintainer, v0.3.3 (11/2025), uses the stock `handlebars` crate (no paragraph/row/table scope rules; table row loops need the `{{removeTableRow}}` hack), no linter/schema, no Vietnamese formatters, no server/PDF |
| docxide-template | Rust | MIT | Generates type-safe Rust structs from `{placeholder}` at compile time. Variable substitution only, no loops/conditions/images. Different segment |
| easy-template-x | TypeScript | MIT | Lightweight, few features |
| XDocReport, docx4j | Java | — | Old, complex |
| JasperReports | Java | — | Designed with its own tool, not Word |
| pdfme, Typst | JS / Rust | — | Generate PDF from their own templates, not Word |

## 3. Commercial
Docmosis, Aspose.Words, Windward, Foxit Document Generation, Adobe Document Generation, Syncfusion, Apryse/Nutrient.

## 4. SaaS APIs
DocuGenerate, PDFMonkey, APITemplate, CraftMyPDF, PDF Generator API, DocRaptor… Mostly HTML- or drag-and-drop-based, priced per document.

## 5. Building blocks (not competitors — reuse)
| Block | License | Role for Bloomcast |
|---|---|---|
| **office2pdf** | Apache-2.0 | Pure-Rust library converting DOCX/XLSX/PPTX → PDF **via Typst** (typst 0.15), no LibreOffice/Chromium/Docker; has WASM, PDF/A-2b, CLI. v0.11.1 (2026-11-23), ~21 releases since 02/2026. **Main reference** for our own Typst backend, and the comparison baseline in the spike — see [ADR-0004](../adr/0004-pdf-converters.md) |
| **Gotenberg** | MIT | Docker API wrapping Chromium + LibreOffice. 8.x (8.30.x); full image ~669 MiB, LibreOffice-only variant ~422 MiB. The official image is `gotenberg/gotenberg` (repo `thecodingmachine/gotenberg` is deprecated) → fallback converter |
| **Typst** | Apache-2.0 | Rust typesetting engine usable as a library (implement the `World` trait, or via `typst-as-lib`). The API changes between versions → pin `typst`, `typst-pdf`, `typst-kit` to the same version |
| **docx-rs** | MIT | High-level DOCX read/write; office2pdf uses a fork, `office2pdf-docx-rs` |

## Gaps
| Gap | Who leaves it open | What Bloomcast does |
|---|---|---|
| Full features + truly open + SaaS allowed | Carbone, docxtemplater | Apache-2.0, no paywall |
| One engine for many languages | Most (docx-handlebars has WASM but few features) | Rust core + bindings/WASM |
| Linter, schema, errors with exact location | Everyone | First-class features |
| Clear scope rules (inline/paragraph/row/table) | docx-handlebars, docxide | Specified in `guide/templates.md` §3 |
| Lightweight, fast PDF without LibreOffice **tied to a template engine** | Template engines all rely on LibreOffice; office2pdf has no templating | Template engine + own Typst backend, a router picks the backend from the lint report |
| Vietnamese localization | Foreign libraries | Formatters + fonts + Vietnamese sample templates |

## Positioning conclusion (after research, 12/2026)
- The idea "Rust core + WASM + Handlebars for DOCX" is **no longer new** (docx-handlebars). The real difference is: **linter + JSON Schema + scope rules + Vietnamese formatters + complete server/PDF + public fidelity tests**.
- The hardest technical problem (DOCX→PDF without LibreOffice) **has already been solved well under Apache-2.0** → Bloomcast writes its own but reads their code and follows it, rather than starting from scratch (ADR-0004).


## Sources
- Carbone CCL: [carbone.io licensing](https://carbone.io/documentation/developer/on-premise-installation/licensing.html), [LICENSE on unpkg](https://unpkg.com/carbone@3.8.2/LICENSE.md)
- docxtemplater: [pricing](https://docxtemplater.com/pricing), [new pricing plans](https://docxtemplater.com/articles/new-pricing-plans)
- docxtpl: [PyPI](https://pypi.org/project/docxtpl/), [docxtpl-ng](https://pypi.org/project/docxtpl-ng/)
- poi-tl: [Maven](https://mvnrepository.com/artifact/com.deepoove/poi-tl)
- docx-handlebars: [docs.rs](https://docs.rs/crate/docx-handlebars/latest)
- docxide-template: [docs.rs](https://docs.rs/crate/docxide-template/latest)
- office2pdf: [docs.rs](https://docs.rs/crate/office2pdf/latest), [GitHub](https://github.com/developer0hye/office2pdf)
- Gotenberg: [releases](https://github.com/thecodingmachine/gotenberg/releases), [pkg.go.dev](https://pkg.go.dev/github.com/gotenberg/gotenberg/v8)
- Typst as a library: [typst-as-lib](https://docs.rs/crate/typst-as-lib/latest), [typst-as-library demo](https://github.com/tfachmann/typst-as-library)
