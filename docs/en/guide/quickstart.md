# Quickstart

Bloomcast comes in parts you can install separately: the CLI, the server (alone or with Docker) and the engine as a library. The current release is the pre-release `0.1.0-alpha.6`.

## 0. Install

**CLI and server binaries** (Linux, macOS; amd64, arm64):

```bash
curl -fsSL https://raw.githubusercontent.com/duongbinh2k1/bloomcast/main/install.sh | sh
```

It installs `bloomcast` and `bloomcast-server` into `~/.local/bin` after checking the archive against the release's `SHA256SUMS`. `BLOOMCAST_VERSION=v0.1.0` picks a release, `BLOOMCAST_INSTALL=/usr/local/bin` another folder. On Windows, download `bloomcast_<version>_windows_amd64.zip` from the release page (CLI only).

**Server with Docker** (fonts included; PDFs from the in-process Typst backend):

```bash
docker compose -f docker/compose.yaml up -d           # published image from ghcr.io
docker compose -f docker/compose.yaml up -d --build   # or build it from source
docker compose -f docker/compose.yaml -f docker/compose.libreoffice.yaml up -d   # with LibreOffice too
```

Add `compose.libreoffice.yaml` (Gotenberg) for PDFs of XLSX/PPTX templates and of documents outside the Typst subset.

**Engine as a library**: `pip install --pre bloomcast` (Python; `--pre` while only pre-releases exist), `npm install @bloomcast/node@next` (Node 22 or later; `@next` while only pre-releases exist), the Java jar from the [release page](https://github.com/duongbinh2k1/bloomcast/releases) (Java 8 or later; not on Maven Central yet), or in Rust `cargo add bloomcast-core@0.1.0-alpha.6` (the version is needed while only pre-releases exist). Each one is shown in the [API guide](api#in-process-sdks); in the browser, try the [playground](../demo).

**CLI with cargo**: `cargo install bloomcast-cli --version 0.1.0-alpha.6` (Rust 1.89 or later), and `cargo install bloomcast-server --version 0.1.0-alpha.6` (1.92) for the server.

**From source** (Rust 1.89+ for the engine and CLI, 1.92 for the server and the Typst PDF backend):

```bash
git clone https://github.com/duongbinh2k1/bloomcast
cd bloomcast
cargo build --release -p bloomcast-cli -p bloomcast-server   # → target/release/
```

## 1. Write a template

Open Word and type tags where the data goes. Format the tags the way the output should look: a bold `{{customer.name}}` prints a bold name.

```
Invoice {{invoice_no}}                     Date: {{issued | date:"DD/MM/YYYY"}}
Customer: {{customer.name}}

| #               | Item          | Qty          | Amount                      |
| {{#each items}}{{@number}} | {{name}} | {{qty}} | {{qty * price | money}}{{/each}} |

Total: {{sum items "amount" | money}} ({{sum items "amount" | words:"vi":"đồng"}})
{{#if note}}Note: {{note}}{{/if}}
```

`{{#each}}` in the first cell and `{{/each}}` in the last cell of one table row repeat that row once per item. The [template guide](templates.md) lists every tag.

## 2. Check it

The repository has ready-made templates under `fixtures/`; `fixtures/invoice-basic/` holds a `template.docx` and its `data.json`. The commands below use your own `invoice.docx`, or that one:

```bash
bloomcast lint fixtures/invoice-basic/template.docx
bloomcast render -t fixtures/invoice-basic/template.docx -d fixtures/invoice-basic/data.json -o out.docx
```

For your own template:

```bash
bloomcast lint invoice.docx                  # syntax errors with their location
bloomcast schema invoice.docx > schema.json  # the JSON the template expects
```

## 3. Render it

```bash
bloomcast render -t invoice.docx -d data.json -o out.docx
bloomcast lint invoice.docx --data data.json   # check data without rendering
```

Missing fields print nothing and are reported as warnings; `--strict` turns them into errors.

## 4. Get a PDF

PDF output comes from the server, which converts with the in-process Typst backend when the document fits its subset and with LibreOffice (Gotenberg) otherwise, when it is started with `docker/compose.libreoffice.yaml`.

```bash
docker compose -f docker/compose.yaml up -d --build   # or: podman compose
curl -s localhost:8080/v1/render \
  -F template=@invoice.docx -F data="$(cat data.json)" -F output=pdf -o out.pdf
```

The reply names the backend that drew the PDF in `X-Bloomcast-Engine`; `GET /v1/stats` counts PDFs per backend and why Typst passed documents on. See [PDF output](pdf.md) for the safe subset.

## 5. From code

Node (`bindings/node`), Python (`bindings/python`) and WASM (`bindings/wasm`) wrap the same engine with the same API:

```ts
import { Engine } from "@bloomcast/node";
const tpl = new Engine({ locale: "vi-VN" }).compile(await fs.readFile("invoice.docx"));
const docx = tpl.render(data);       // Buffer
```

```python
import bloomcast
tpl = bloomcast.Engine(locale="vi-VN").compile(open("invoice.docx", "rb").read())
docx = tpl.render(data)              # bytes
```

Compile once and render many times: a compiled template is safe to share between threads. Build steps for each binding are in the [API guide](api.md).
