---
layout: home
title: Bloomcast
hero:
  name: Bloomcast
  text: Fill Office templates with JSON, formatting intact.
  tagline: Templates written in Word, Excel or PowerPoint by the people who own the documents. Developers send JSON. Out come DOCX, XLSX, PPTX or a PDF in milliseconds.
  actions:
    - theme: brand
      text: Quickstart
      link: /en/guide/quickstart
    - theme: alt
      text: Try it in the browser
      link: /en/demo
    - theme: alt
      text: Template syntax
      link: /en/guide/templates
    - theme: alt
      text: GitHub
      link: https://github.com/duongbinh2k1/bloomcast
features:
  - title: Formatting stays
    details: Untouched parts are written back byte for byte. Tags Word split over several runs are merged first, so a bold tag prints bold text.
    link: /en/DESIGN#compile-pipeline
  - title: Loops that follow the document
    details: A loop in one table row repeats the row, across paragraphs it repeats paragraphs, with scope="slide" it repeats slides. Spreadsheet formulas and merges follow the rows.
    link: /en/guide/templates#_3-loops
  - title: Errors that point at the spot
    details: lint names the part, paragraph, table and cell. schema tells developers which JSON to send; data is checked before rendering.
    link: /en/guide/templates#_9-errors-warnings
  - title: Fast PDF without LibreOffice
    details: An in-process Typst backend draws a small page in about 16 ms. Documents outside its subset go to LibreOffice automatically.
    link: /en/guide/pdf
  - title: One engine, every language
    details: A Rust core behind a CLI, a REST server, Node, Python, Java and WASM, all producing byte-identical output.
    link: /en/guide/api
  - title: Vietnamese first
    details: Numbers in words, VND, dates and diacritics handled correctly, alongside en-US. Apache-2.0 with nothing held back.
    link: /en/guide/templates#_5-formatters-pipe
---

Bloomcast fills JSON data into Office templates (DOCX, XLSX, PPTX) written in Word, Excel or PowerPoint, and returns the filled document or a PDF, keeping the template's formatting.

## Guides

| Document | What it covers |
|---|---|
| [Quickstart](guide/quickstart.md) | Install, write a first template, render it from the CLI, the server or code |
| [Template syntax](guide/templates.md) | Variables, loops, conditions, formatters, images, QR codes, rich text, arithmetic, spreadsheets, slides, error codes, JSON Schema. **Source of truth for the parser.** |
| [API and SDKs](guide/api.md) | REST server, stored templates, batch jobs, Node, Python, Java, WASM, CLI |
| [PDF output](guide/pdf.md) | Converters, the Typst fast path and its safe subset, LibreOffice through Gotenberg, fonts |

## Reference

| Document | What it covers |
|---|---|
| [Design](DESIGN.md) | Architecture, compile and render pipelines, OOXML pitfalls, safety limits |
| [Testing and fidelity](testing.md) | Golden fixtures, visual scores against Word, fuzzing, benchmarks |
| [Why Bloomcast, and how it compares](comparison.md) | The problem, positioning, other engines and libraries |
| [Roadmap](../ROADMAP.md) | Milestones, release gates, open questions and risks |
| [Decision records](../adr/index.md) | Settled architecture decisions (English only) |

## Research notes

| Note | What it covers |
|---|---|
| [office2pdf](notes/office2pdf.md) | Reading office2pdf's DOCX → Typst code, and lessons from building our backend |
| [docx-handlebars](notes/docx-handlebars.md) | How another engine merges split runs, and the bugs to avoid |
| [Real templates](notes/template-survey.md) | General lessons from real business templates (no specifics kept) |

## Languages

English is the source of truth. The Vietnamese translation in [`docs/vi/`](../vi/index.md) has the same file names; change the English file first and the Vietnamese one in the same change. Decision records and the roadmap are English only.

## Glossary

- **Template**: an Office file (DOCX, XLSX, PPTX) containing tags.
- **Tag**: a `{{ … }}` snippet in the template that the engine replaces with data.
- **Compile**: parse a template into an intermediate representation (IR); done once and cached.
- **Render**: fill data into the IR and write an Office file.
- **Convert**: turn a rendered Office file into PDF.
- **Safe subset**: the Word features the Typst fast path lays out; anything else goes to LibreOffice.
- **Run**: a span of text with one formatting in OOXML (`<w:r>`).
