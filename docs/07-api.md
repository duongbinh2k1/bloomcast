# 07 — API & SDK

> Tiếng Việt: [vi/07-api.md](vi/07-api.md)

## REST API (docgen-server)

### Available now (v0.1)
`docgen-server` (crate `crates/server`) serves `GET /healthz`, `POST /v1/render`, `POST /v1/lint` and `POST /v1/schema`; the rest of this section is the target design.
- **Request**: JSON with `template.inline` (base64 .docx), `data`, `output` (`docx` default, `pdf`, `pdfa` = PDF/A-2b) and `options` (`strict`, `locale`, `strip_comments`, `engine`: `auto` or `libreoffice`); or `multipart/form-data` with a `template` file and `data`, `output`, `options` text fields. Unknown fields → 400. `template.id` (stored templates) → 400 until template storage exists.
- **Success**: the file, with `Content-Type`, `Content-Disposition`, `X-Docgen-Engine` (`docgen` for DOCX, the converter's name for PDF), `X-Docgen-Warnings` (count) and `X-Docgen-Warning-Codes` (e.g. `W101,W102`).
- **Errors**: JSON `{"code", "message", "errors"?, "warnings"?}`; template diagnostics carry their `location`.

  | Status | `code` | When |
  |---|---|---|
  | 400 | `BAD_REQUEST` | malformed JSON/base64/fields, unknown `engine` |
  | 401 | `UNAUTHORIZED` | API key set and `Authorization: Bearer` missing or wrong |
  | 413 | `TOO_LARGE` | body over the limit |
  | 415 | `UNSUPPORTED_MEDIA_TYPE` | neither JSON nor multipart |
  | 422 | `E…` | template or data errors (E001–E011, strict mode), not a DOCX (E006), bad locale (E010) |
  | 501 | `PDF_UNAVAILABLE` | PDF asked for, no converter configured |
  | 502 | `CONVERTER_FAILED` | Gotenberg failed or is unreachable |
  | 504 | `TIMEOUT` | over the time limit (render + conversion) |
- `POST /v1/lint` takes the same template forms and answers `200 {"ok", "errors", "warnings"}`; with `data`, the data is checked against the template too (`04-template-syntax.md` §10; `options.strict` makes its problems errors). Its warnings include W201 for each feature a configured PDF backend cannot lay out.
- `POST /v1/schema` takes the same template forms and answers `200` with the JSON Schema of the data; template errors are `422` as for render.
- `GET /healthz` → `{"status": "ok", "pdf": ["libreoffice"]}` (open even with an API key).
- **Configuration** (environment): `DOCGEN_ADDR` (`0.0.0.0:8080`), `DOCGEN_GOTENBERG_URL` (unset: PDF disabled), `DOCGEN_MAX_BODY_MB` (50), `DOCGEN_TIMEOUT_SECS` (60), `DOCGEN_API_KEY` (unset: open; a warning is logged). Renders run on the blocking pool, at most one per CPU at a time. Images must be inline (`{"data": …}`): the server has no image resolver yet.
- `docker compose -f docker/compose.yaml up --build` (or `podman compose`) starts the server and Gotenberg (with Carlito, Caladea, Liberation and Noto fonts); Gotenberg is not published outside the compose network.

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
Available in v0.1 (`bindings/node`, types in `index.d.ts`):
```ts
import { Engine, DocgenError } from "@docgen/node";
const engine = new Engine({ locale: "vi-VN", strict: false, stripComments: true });
const tpl = engine.compile(await fs.readFile("contract.docx")); // throws DocgenError on template errors
console.log(tpl.lint());                                         // { ok, errors, warnings }
console.log(tpl.lint(data));                                     // + data problems (W101/W102)
const schema = tpl.schema();                                     // JSON Schema of the data
const docx: Buffer = tpl.render({ contract_no: "HD-2026-015", items: [...] });
const { docx: out, warnings } = tpl.renderWithReport(data);
const viaPool: Buffer = await tpl.renderAsync(data);             // libuv thread pool
engine.lint(buffer);                                             // report without throwing
```
- `DocgenError` has `code` (first error code) and `diagnostics` (`{code, message, location}`); data that is not an object throws `TypeError`.
- A compiled template is reusable and safe to render concurrently. Prebuilt binaries: linux x64/arm64 (glibc, musl), macOS x64/arm64, Windows x64.
- Planned: host formatters and image resolvers from JS.

### Python
Available (`bindings/python`, PyO3 + maturin, one abi3 wheel per platform for CPython 3.9+; types in `docgen/_native.pyi`):
```python
import docgen
engine = docgen.Engine(locale="vi-VN", strict=False, strip_comments=True)
tpl = engine.compile(open("contract.docx", "rb").read())  # raises docgen.DocgenError on template errors
tpl.lint()                                                 # {"ok", "errors", "warnings"}
tpl.lint(data)                                             # + data problems (W101/W102)
schema = tpl.schema()                                      # JSON Schema of the data
docx: bytes = tpl.render({"contract_no": "HD-2026-015", "signed_on": date.today()})
docx, warnings = tpl.render_with_report(data)
engine.lint(template_bytes)                                # report without raising
```
- Data is a `dict`; besides JSON values it takes `bytes` (image data, sent as base64), `Decimal` (its exact text, for `number`/`money`), `date`/`datetime` (ISO text, for `date`) and tuples. Anything else, non-string keys, NaN, or nesting past 128 levels (a cycle) raises `TypeError`/`ValueError`.
- Rendering releases the GIL: one compiled template renders from several threads at once.
- `DocgenError` has `code` and `diagnostics`, as in Node.
- Build: `cd bindings/python && maturin develop` (or `maturin build --release`); tests: `python -m unittest discover -s tests`.

### WASM (browsers, Node, workers)
Available (`bindings/wasm`, wasm-bindgen): the same engine with no server and no native module; output is byte-identical to the native engine.
```js
import init, { Engine } from "./pkg/web/docgen.js";   // pkg/node/docgen.js for Node (CommonJS)
await init();
const tpl = new Engine({ locale: "vi-VN", strict: false }).compile(new Uint8Array(buffer));
const docx /* Uint8Array */ = tpl.render(data);
const { docx: out, warnings } = tpl.renderWithReport(data);
tpl.lint(data); tpl.schema(); new Engine().lint(bytes);
```
- Errors are `Error`s named `DocgenError` with `code` and `diagnostics`; unknown engine options are E010; data that is not a plain object throws `TypeError`. Images take base64 strings.
- Build without rustup: `podman build -t docgen-wasm -f docker/wasm.Dockerfile docker && podman run --rm -v "$PWD":/src -v docgen-wasm-target:/target docgen-wasm sh docker/wasm.sh` → `bindings/wasm/pkg/{node,web}` (about 1.4 MB of WASM before compression); tests: `node --test bindings/wasm/test`.
- Demo page `bindings/wasm/demo/index.html` (serve `bindings/wasm` over HTTP and open `/demo/`): pick a template, see its lint report and JSON Schema, fill placeholder data from the schema, check the data, render and download the DOCX — all in the page, nothing is uploaded. PDF output still needs a converter (server).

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
docgen lint contract.docx --data data.json [--strict]   # also check data against the template
docgen schema contract.docx > schema.json      # JSON Schema of the data
docgen render -t contract.docx -d data.json -o out.pdf --engine typst   # planned (PDF output is refused for now)
```
- `-` reads data from standard input / writes the document to standard output. Warnings go to standard error; on failure no output file is written.
- `lint --format json` prints `{"template", "ok", "errors": [...], "warnings": [...]}`, each diagnostic with `code`, `message` and `location` (`part`, `paragraph`, `table`, `snippet`).
- Exit codes: `0` success, `1` template/data/IO errors (or warnings with `--deny-warnings`), `2` invalid command line.
