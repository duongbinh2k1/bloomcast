# Quickstart

Bloomcast is not published to crates.io, npm or PyPI yet. Until the first release, build it from source with Rust 1.89 or newer (1.92 for the server and the Typst PDF backend).

```bash
git clone https://github.com/duongbinh2k1/bloomcast
cd bloomcast
cargo build --release -p bloomcast-cli    # → target/release/bloomcast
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

PDF output comes from the server, which converts with the in-process Typst backend when the document fits its subset and with LibreOffice (Gotenberg) otherwise.

```bash
docker compose -f docker/compose.yaml up -d --build   # or: podman compose
curl -s localhost:8080/v1/render \
  -F template=@invoice.docx -F data="$(cat data.json)" -F output=pdf -o out.pdf
```

The reply names the backend that drew the PDF in `X-Bloomcast-Engine`. See [PDF output](pdf.md) for the safe subset.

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
