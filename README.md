<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
  <img src="docs/assets/logo-light.svg" alt="Bloomcast" height="64">
</picture>

### Fill Office templates with JSON. Get DOCX, XLSX, PPTX or PDF back, formatting intact.

Templates are written in Word, Excel or PowerPoint by the people who own the documents. Developers send JSON. Bloomcast fills the data in without touching anything else, and turns the result into a PDF in milliseconds when it can.

[![CI](https://github.com/duongbinh2k1/bloomcast/actions/workflows/ci.yml/badge.svg)](https://github.com/duongbinh2k1/bloomcast/actions/workflows/ci.yml)
[![Rust 1.89+](https://img.shields.io/badge/rust-1.89%2B-E8661A.svg)](https://www.rust-lang.org)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Status: pre-release](https://img.shields.io/badge/status-pre--release-orange.svg)](docs/ROADMAP.md)

[Getting started](docs/en/guide/getting-started.md) · [Template syntax](docs/en/guide/templates.md) · [API](docs/en/guide/api.md) · [Design](docs/en/DESIGN.md) · [Tiếng Việt](docs/vi/README.md)

</div>

---

## Why

Document generation engines that work well are usually open-core: images, tables, HTML or spreadsheets cost extra, or the license forbids running them as a service. The fully open ones are tied to one language. Most rely on LibreOffice for PDF, which is heavy and slow.

Bloomcast is one engine for all of it, under Apache-2.0 with nothing held back:

- **Formatting stays.** Parts the engine does not touch are written back byte for byte. A tag Word split over several runs is merged first, so `{{name}}` in bold prints a bold name.
- **Errors point at the spot.** `lint` reports a problem with its part, paragraph, table and cell. `schema` tells developers exactly which JSON to send, and `lint --data` checks data before rendering.
- **Fast PDF without LibreOffice.** An in-process Typst backend draws a small page in about 16 ms. Documents outside its subset go to LibreOffice automatically.
- **Runs everywhere.** One Rust core behind a CLI, a REST server, Node, Python and WASM, all producing byte-identical output.
- **Vietnamese first.** Numbers in words, VND, dates and diacritics handled correctly, alongside en-US.

## Quickstart

Bloomcast is not published yet; build it from source (Rust 1.89+):

```bash
cargo build --release -p bloomcast-cli
./target/release/bloomcast render -t invoice.docx -d data.json -o out.docx
```

For PDF output, start the server and Gotenberg:

```bash
docker compose -f docker/compose.yaml up -d --build
curl -s localhost:8080/v1/render -F template=@invoice.docx -F data="$(cat data.json)" -F output=pdf -o out.pdf
```

Or from code:

```ts
import { Engine } from "@bloomcast/node";
const tpl = new Engine({ locale: "vi-VN" }).compile(templateBytes); // compile once
const docx = tpl.render({ customer: { name: "Ánh Dương" }, items });  // render many times
```

## What a template looks like

```
Invoice {{invoice_no}}                          Date: {{issued | date:"DD/MM/YYYY"}}
Customer: {{customer.name}}

| {{#each items}}{{@number}} | {{name}} | {{qty}} | {{qty * price | money}}{{/each}} |

Total: {{sum items "amount" | money}}
In words: {{sum items "amount" | words:"vi":"đồng"}}
{{#if note}}Note: {{note}}{{/if}}
{{%qr payment.link width="3cm"}}
```

A loop in one table row repeats the row; across paragraphs it repeats the paragraphs; with `scope="slide"` it repeats PowerPoint slides. Pictures, QR codes, barcodes, HTML rich text, sub-templates and spreadsheet rows work the same way. Everything is in the [template guide](docs/en/guide/templates.md).

## How it works

```mermaid
flowchart LR
  T[template<br/>DOCX · XLSX · PPTX] --> C[compile<br/>normalize runs · parse tags · scope blocks]
  C --> IR[(compiled template<br/>static XML + dynamic nodes)]
  D[JSON data] --> R
  IR --> R[render<br/>walk the IR, write bytes]
  R --> O[DOCX · XLSX · PPTX]
  O --> X{convert}
  X -->|safe subset| TY[Typst, in process]
  X -->|everything else| LO[LibreOffice via Gotenberg]
  TY --> P[PDF · PDF/A]
  LO --> P
```

A template is compiled once into an intermediate representation and cached; rendering only walks it and concatenates bytes. The core does no file or network I/O, so it also builds for WebAssembly. Details are in [Design](docs/en/DESIGN.md).

| Crate | Role |
|---|---|
| `bloomcast-ooxml` | Package read/write with safety limits; untouched parts stay byte-identical |
| `bloomcast-core` | Normalize, parse, compile, render, lint, schema, formatters |
| `bloomcast-convert` | `Converter` trait, router, Gotenberg backend |
| `bloomcast-typst` | In-house DOCX → Typst → PDF fast path |
| `bloomcast-server` | REST API: render, lint, schema, stored templates, batch jobs |
| `bloomcast-cli` | `render`, `lint`, `schema` |
| `bindings/` | Node (napi-rs), Python (PyO3), WASM (wasm-bindgen) |

## Documentation

| | English | Tiếng Việt |
|---|---|---|
| Getting started | [guide/getting-started.md](docs/en/guide/getting-started.md) | [guide/getting-started.md](docs/vi/guide/getting-started.md) |
| Template syntax | [guide/templates.md](docs/en/guide/templates.md) | [guide/templates.md](docs/vi/guide/templates.md) |
| API and SDKs | [guide/api.md](docs/en/guide/api.md) | [guide/api.md](docs/vi/guide/api.md) |
| PDF output | [guide/pdf.md](docs/en/guide/pdf.md) | [guide/pdf.md](docs/vi/guide/pdf.md) |
| Design | [DESIGN.md](docs/en/DESIGN.md) | [DESIGN.md](docs/vi/DESIGN.md) |
| Testing and fidelity | [testing.md](docs/en/testing.md) | [testing.md](docs/vi/testing.md) |
| Comparison | [comparison.md](docs/en/comparison.md) | [comparison.md](docs/vi/comparison.md) |
| Roadmap · Decisions | [ROADMAP.md](docs/ROADMAP.md) · [adr/](docs/adr/) | (English only) |

## Status

Pre-release. DOCX, XLSX and PPTX templates, the server, the three bindings and the Typst fast path all work and are tested (golden fixtures, visual scores against Word PDFs, fuzzing). Nothing is on crates.io, npm or PyPI yet, and the API may still change before 0.1.0. See the [roadmap](docs/ROADMAP.md).

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. In short: every syntax change updates the template guide and adds a fixture, every renderer change keeps the golden tests passing, and real templates from your organization never go into the repository.

## Security

Templates are untrusted input. Please report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

[Apache-2.0](LICENSE). Every feature, including running Bloomcast as a service.
