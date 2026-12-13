# Bloomcast documentation

> Tiếng Việt: [../vi/README.md](../vi/README.md)

Bloomcast fills JSON data into Office templates (DOCX, XLSX, PPTX) written in Word, Excel or PowerPoint, and returns the filled document or a PDF, keeping the template's formatting.

## Guides

| Document | What it covers |
|---|---|
| [Getting started](guide/getting-started.md) | Install, write a first template, render it from the CLI, the server or code |
| [Template syntax](guide/templates.md) | Variables, loops, conditions, formatters, images, QR codes, rich text, arithmetic, spreadsheets, slides, error codes, JSON Schema. **Source of truth for the parser.** |
| [API and SDKs](guide/api.md) | REST server, stored templates, batch jobs, Node, Python, WASM, CLI |
| [PDF output](guide/pdf.md) | Converters, the Typst fast path and its safe subset, LibreOffice through Gotenberg, fonts |

## Reference

| Document | What it covers |
|---|---|
| [Design](DESIGN.md) | Architecture, compile and render pipelines, OOXML pitfalls, safety limits |
| [Testing and fidelity](testing.md) | Golden fixtures, visual scores against Word, fuzzing, benchmarks |
| [Why Bloomcast, and how it compares](comparison.md) | The problem, positioning, other engines and libraries |
| [Roadmap](../ROADMAP.md) | Milestones, release gates, open questions and risks |
| [Decision records](../adr/) | Settled architecture decisions (English only) |

## Research notes

| Note | What it covers |
|---|---|
| [office2pdf](notes/office2pdf.md) | Reading office2pdf's DOCX → Typst code, and lessons from building our backend |
| [docx-handlebars](notes/docx-handlebars.md) | How another engine merges split runs, and the bugs to avoid |
| [Real templates](notes/template-survey.md) | General lessons from real business templates (no specifics kept) |

## Languages

English is the source of truth. The Vietnamese translation in [`docs/vi/`](../vi/README.md) has the same file names; change the English file first and the Vietnamese one in the same change. Decision records and the roadmap are English only.

## Glossary

- **Template**: an Office file (DOCX, XLSX, PPTX) containing tags.
- **Tag**: a `{{ … }}` snippet in the template that the engine replaces with data.
- **Compile**: parse a template into an intermediate representation (IR); done once and cached.
- **Render**: fill data into the IR and write an Office file.
- **Convert**: turn a rendered Office file into PDF.
- **Safe subset**: the Word features the Typst fast path lays out; anything else goes to LibreOffice.
- **Run**: a span of text with one formatting in OOXML (`<w:r>`).
