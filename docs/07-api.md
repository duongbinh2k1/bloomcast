# 07 — API & SDK

> Tiếng Việt: [vi/07-api.md](vi/07-api.md)

## REST API (docgen-server)

### Templates
| Method | Path | Description |
|---|---|---|
| `POST` | `/v1/templates` | Upload a template (multipart). Returns `id`, `version`, lint report, schema |
| `GET` | `/v1/templates/{id}` | Info + versions |
| `PUT` | `/v1/templates/{id}` | Upload a new version |
| `GET` | `/v1/templates/{id}/schema?version=` | JSON Schema of the data |
| `POST` | `/v1/lint` | Lint a template file without storing it |
| `DELETE` | `/v1/templates/{id}` | Delete |

### Render
```http
POST /v1/render
Content-Type: application/json

{
  "template": { "id": "sales-contract", "version": 3 },   // or "inline": "<base64>"
  "data": { ... },
  "output": "pdf",               // docx | pdf | pdfa
  "options": { "strict": false, "locale": "vi-VN", "engine": "auto", "strip_comments": true }   // engine: auto | typst | libreoffice | graph
}
```
- Synchronous: returns the file (`application/pdf` or docx), headers `X-Docgen-Engine`, `X-Docgen-Warnings`.
- `strip_comments`: remove the template's comments from the output (see W104). Default `true`.
- Errors: `422` with a list of errors with locations (format in `04-template-syntax.md` §9).

### Batch / async
```http
POST /v1/jobs
{ "template": {...}, "items": [ {data...}, ... ], "output": "pdf",
  "merge": false, "webhook": "https://..." }
```
→ `202 { "job_id": "..." }`; `GET /v1/jobs/{id}`; results via an expiring download link or a webhook.

### Other
- `GET /healthz`, `GET /metrics` (Prometheus).
- Auth: API key (`Authorization: Bearer` header), can be disabled for internal use.
- OpenAPI spec generated automatically (`utoipa`).

## In-process SDKs

### Node
```ts
import { Engine } from "@docgen/node";
const engine = new Engine({ locale: "vi-VN" });
const tpl = engine.compile(await fs.readFile("contract.docx"));
console.log(tpl.lint(), tpl.schema());
const docx: Buffer = tpl.render({ contract_no: "HD-2026-015", items: [...] });
```

### Python
```python
from docgen import Engine
tpl = Engine(locale="vi-VN").compile(open("contract.docx", "rb").read())
docx = tpl.render({"contract_no": "HD-2026-015"})
```

### Java (via WASM or a REST client)
> Pure-Java WASM runtime: Chicory reached 1.0 and was renamed **Endive** (a Bytecode Alliance project). Interpreter mode is slow; AOT (Wasm → JVM bytecode, with a Maven plugin generating it at build time) is much faster but still labeled experimental. Must be measured in a spike before promising support (Q5).
```java
DocGen engine = DocGen.create();
byte[] docx = engine.compile(templateBytes).render(jsonString);

DocGenClient client = new DocGenClient("http://docgen:8080");
byte[] pdf = client.render(RenderRequest.of("sales-contract", data, Format.PDF));
```

### CLI
```
docgen lint contract.docx                      # errors/warnings with locations; alias: check
docgen lint --format json --deny-warnings contract.docx
docgen render -t contract.docx -d data.json -o out.docx
cat data.json | docgen render -t contract.docx -d - -o - > out.docx
docgen render -t contract.docx -d data.json -o out.docx --strict --locale en-US --image-dir ./images --keep-comments
docgen schema contract.docx > schema.json      # planned
docgen render -t contract.docx -d data.json -o out.pdf --engine typst   # planned (PDF output is refused for now)
```
- `-` reads data from standard input / writes the document to standard output. Warnings go to standard error; on failure no output file is written.
- `lint --format json` prints `{"template", "ok", "errors": [...], "warnings": [...]}`, each diagnostic with `code`, `message` and `location` (`part`, `paragraph`, `table`, `snippet`).
- Exit codes: `0` success, `1` template/data/IO errors (or warnings with `--deny-warnings`), `2` invalid command line.
