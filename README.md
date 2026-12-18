<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
  <img alt="Bloomcast" src="docs/assets/logo-light.svg" height="64">
</picture>

### Fill Office templates with JSON. Get DOCX, XLSX, PPTX or PDF back, formatting intact.

Templates are written in Word, Excel or PowerPoint by the people who own the documents. Developers send JSON. Bloomcast fills the data in without touching anything else, and turns the result into a PDF in milliseconds when it can.

[![CI](https://github.com/duongbinh2k1/bloomcast/actions/workflows/ci.yml/badge.svg)](https://github.com/duongbinh2k1/bloomcast/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/rust-1.89%2B-CE422B?logo=rust&logoColor=white)](Cargo.toml)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue)](LICENSE)
[![Status](https://img.shields.io/badge/status-pre--release-ff7a1a)](docs/ROADMAP.md)

[Documentation](https://duongbinh2k1.github.io/bloomcast/) · [Quickstart](docs/en/guide/quickstart.md) · [Template syntax](docs/en/guide/templates.md) · [How it compares](docs/en/comparison.md) · [Design](docs/en/DESIGN.md) · [Tiếng Việt](docs/vi/guide/quickstart.md)

</div>

---

## Why Bloomcast

Document generation engines that work well are usually open-core: images, tables, HTML or spreadsheets cost extra, or the license forbids running them as a service. The fully open ones are tied to one language. Most rely on LibreOffice for PDF, which is heavy and slow.

Bloomcast is one engine for all of it, under Apache-2.0 with nothing held back:

- **Formatting stays.** Parts the engine does not touch are written back byte for byte. A tag Word split over several runs is merged first, so `{{name}}` in bold prints a bold name.
- **Errors point at the spot.** `lint` reports a problem with its part, paragraph, table and cell. `schema` tells developers exactly which JSON to send, and `lint --data` checks data before rendering.
- **Fast PDF without LibreOffice.** An in-process Typst backend draws a small page in about 16 ms. Documents outside its subset go to LibreOffice automatically.
- **Runs everywhere.** One Rust core behind a CLI, a REST server, Node, Python, Java and WASM, all producing byte-identical output.
- **Vietnamese first.** Numbers in words, VND, dates and diacritics handled correctly, alongside en-US.

## Install

Pick the part you need. Each one works on its own.

| You want | Install | Notes |
|---|---|---|
| The CLI (`render`, `lint`, `schema`) and the server binary | `curl -fsSL https://raw.githubusercontent.com/duongbinh2k1/bloomcast/main/install.sh \| sh` | Linux and macOS, amd64 and arm64; checks `SHA256SUMS`. Windows: the `.zip` on the release page |
| The server with PDF output | `docker compose -f docker/compose.yaml up -d` | Pulls `ghcr.io/duongbinh2k1/bloomcast/server` (PDF through Typst); add `-f docker/compose.libreoffice.yaml` for LibreOffice, `--build` to build from source |
| The engine in your app | `npm install @bloomcast/node@next`, `pip install --pre bloomcast` | `@next` and `--pre` while only pre-releases exist. Java: the jar attached to each release ([bindings/java](bindings/java/README.md)). Rust: `cargo add bloomcast-core@0.1.0-alpha.6`; the CLI also installs with `cargo install bloomcast-cli --version 0.1.0-alpha.6` |
| Everything from source | `cargo build --release -p bloomcast-cli -p bloomcast-server` | Rust 1.89+ for the engine and CLI, 1.92 for the server and the Typst backend |

The current release is the pre-release `0.1.0-alpha.6`. See [Quickstart](docs/en/guide/quickstart.md) for every path.

## Quickstart

From a clone of this repository:

```bash
cargo build --release -p bloomcast-cli
./target/release/bloomcast render -t fixtures/invoice-basic/template.docx \
  -d fixtures/invoice-basic/data.json -o out.docx
```

For PDF output, start the server:

```bash
docker compose -f docker/compose.yaml up -d --build
curl -s localhost:8080/v1/render -F template=@fixtures/invoice-basic/template.docx \
  -F data="$(cat fixtures/invoice-basic/data.json)" -F output=pdf -o out.pdf
```

Or from code, compiling once and rendering many times:

```ts
// Node: npm install @bloomcast/node@next
import { Engine } from "@bloomcast/node";
const tpl = new Engine({ locale: "vi-VN" }).compile(templateBytes);
const docx = tpl.render({ customer: { name: "Ánh Dương" }, items });
```

```python
# Python: pip install --pre bloomcast
import bloomcast
tpl = bloomcast.Engine(locale="vi-VN").compile(template_bytes)
docx = tpl.render({"customer": {"name": "Ánh Dương"}, "items": items})
```

```java
// Java 8+: the jar from the release page
try (Engine engine = Engine.builder().locale("vi-VN").build();
     Template tpl = engine.compile(templateBytes)) {
    byte[] docx = tpl.render(dataMap);
}
```

```rust
// Rust: cargo add bloomcast-core@0.1.0-alpha.6
let engine = Engine::new(Options { locale: "vi-VN".into(), ..Options::default() });
let tpl = engine.compile(&template_bytes)?;
let docx = engine.render(&tpl, &data)?.document;
```

In the browser, the WASM build does the same: try it on the [playground](https://duongbinh2k1.github.io/bloomcast/en/demo). Every API is in the [API guide](docs/en/guide/api.md#in-process-sdks).

## A template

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
| `bindings/` | Node (napi-rs), Python (PyO3), Java (JNI), WASM (wasm-bindgen) |

## Deploy

- **CLI:** one `bloomcast` binary for `render`, `lint` and `schema`; no runtime needed. Release archives and [install.sh](install.sh) are built by the [release workflow](.github/workflows/release.yml) on each tag, with signed checksums.
- **Server:** `bloomcast-server`, with PDFs from the in-process Typst backend and, optionally, Gotenberg for LibreOffice conversion. [docker/compose.yaml](docker/compose.yaml) starts the server from the published image (multi-arch, signed), with fonts for the Typst backend and a volume for stored templates; [docker/compose.libreoffice.yaml](docker/compose.libreoffice.yaml) adds Gotenberg. The binary from the release archive runs without Docker; point `BLOOMCAST_GOTENBERG_URL` at a Gotenberg for LibreOffice output and `BLOOMCAST_FONT_DIR` at a font folder for Typst. Settings are environment variables (`BLOOMCAST_*`), listed in the [API guide](docs/en/guide/api.md).
- **In your app:** the Node, Python, Java and WASM bindings render in process; PDF still needs the server or your own converter.

## Documentation

| | English | Tiếng Việt |
|---|---|---|
| Quickstart | [quickstart.md](docs/en/guide/quickstart.md) | [quickstart.md](docs/vi/guide/quickstart.md) |
| Template syntax | [templates.md](docs/en/guide/templates.md) | [templates.md](docs/vi/guide/templates.md) |
| API and SDKs | [api.md](docs/en/guide/api.md) | [api.md](docs/vi/guide/api.md) |
| PDF output | [pdf.md](docs/en/guide/pdf.md) | [pdf.md](docs/vi/guide/pdf.md) |
| Design | [DESIGN.md](docs/en/DESIGN.md) | [DESIGN.md](docs/vi/DESIGN.md) |
| Testing and fidelity | [testing.md](docs/en/testing.md) | [testing.md](docs/vi/testing.md) |

Also see: [architecture decisions](docs/adr/index.md), [comparison](docs/en/comparison.md), [changelog](CHANGELOG.md), [roadmap](docs/ROADMAP.md). The same pages are published at [duongbinh2k1.github.io/bloomcast](https://duongbinh2k1.github.io/bloomcast/).

## Status

Pre-release (`0.1.0-alpha.6`). DOCX, XLSX and PPTX templates, the server, the four bindings and the Typst fast path all work and are tested (golden fixtures, visual scores against Word PDFs, fuzzing). The Python package is on PyPI, the Node package on npm and the crates on crates.io; the Java jar is not on Maven Central yet (it is attached to each GitHub release). The API may still change before 0.1.0. What has shipped is in the [changelog](CHANGELOG.md); planned work is in the [roadmap](docs/ROADMAP.md).

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. In short: every syntax change updates the template guide and adds a fixture, every renderer change keeps the golden tests passing, and real templates from your organization never go into the repository.

## Security

Templates are untrusted input. Please report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

[Apache-2.0](LICENSE). Every feature, including running Bloomcast as a service.
