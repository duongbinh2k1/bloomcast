# bloomcast — Project documentation

> Tiếng Việt: [vi/README.md](vi/README.md)

> A truly open-source Office template engine: full features with no paywall, runs from any language, with a linter and schema for template authors.

## Reading order

| # | Document | Contents |
|---|---|---|
| 01 | [Vision & positioning](01-vision.md) | Problem, users, differentiators, scope, license |
| 02 | [Competitors](02-competitors.md) | Map of existing products, gaps |
| 03 | [Architecture](03-architecture.md) | Layers, processing flow, repo layout, technology |
| 04 | [Template syntax spec](04-template-syntax.md) | Variables, loops, conditions, formatters, images… |
| 05 | [Rendering engine](05-rendering-engine.md) | OOXML handling, format preservation, compile/cache |
| 06 | [Converters & PDF](06-converters.md) | `Converter` trait, Typst fast path, LibreOffice, plugins |
| 07 | [API & SDK](07-api.md) | Server REST API, library APIs per language |
| 08 | [Testing & fidelity](08-testing-fidelity.md) | Fixtures, image comparison, benchmarks |
| 09 | [Roadmap](09-roadmap.md) | Milestones v0.1 → v1.0, completion criteria |
| 10 | [Open questions & risks](10-open-questions.md) | Decisions pending, things to verify, research/spike log |
| 11 | [Feasibility](11-feasibility.md) | Technical, market, resources, legal; go/no-go gates after M0 |
| 12 | [Development plan](12-development-plan.md) | M0 and v0.1 broken into work batches, outline of v0.2–v0.3 |
| 13 | [office2pdf code notes](13-office2pdf-notes.md) | Lessons for our own Typst backend |
| 14 | [docx-handlebars code notes](14-docx-handlebars-notes.md) | Run merging, bugs to avoid, lessons for core |
| 15 | [Real template survey](15-template-survey.md) | M0.1 results: table loops, split runs, safe subset |
| — | [ADR](adr/) | Architecture decisions already made |

## Languages
- **English (`docs/`) is the source of truth.** The Vietnamese translation lives in [`docs/vi/`](vi/README.md) with the same file names.
- Change the English file first, then update the Vietnamese file in the same change. If they disagree, English wins.

## Glossary

- **Template**: an Office file (DOCX/XLSX/PPTX) containing tags.
- **Tag**: a `{{ ... }}` snippet in the template that the engine replaces with data.
- **Compile**: parse a template into an intermediate representation (IR); done once and cached.
- **Render**: fill data into the IR and write an Office file.
- **Convert**: turn a rendered Office file into PDF.
- **Safe subset**: the set of Word features fully supported by the fast path (Typst).
- **Run**: a span of text with one formatting in OOXML (`<w:r>`).
