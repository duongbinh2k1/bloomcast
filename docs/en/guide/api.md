# API and SDKs

## REST API (bloomcast-server)

### Available now (v0.1)
`bloomcast-server` (crate `crates/server`) serves `GET /healthz`, `GET /openapi.json`, `POST /v1/render`, `POST /v1/lint`, `POST /v1/schema`, `GET /v1/stats`, the stored-template routes and the batch jobs below. There is no `/metrics` endpoint yet.
- **Request**: JSON with `template.inline` (base64 .docx), `data`, `output` (`docx` default, `pdf`, `pdfa` = PDF/A-2b) and `options` (`strict`, `locale`, `strip_comments`, `engine`: `auto`, `typst` or `libreoffice`); or `multipart/form-data` with a `template` file and `data`, `output`, `options` text fields. Unknown fields → 400. A stored template is `template.id` (+ optional `template.version`, default the latest) in JSON, or `template_id`/`template_version` fields in multipart; send either it or an inline template.
- **Success**: the file, with `Content-Type`, `Content-Disposition`, `X-Bloomcast-Engine` (`bloomcast` for DOCX, the converter's name for PDF), `X-Bloomcast-Warnings` (count) and `X-Bloomcast-Warning-Codes` (e.g. `W101,W102`), and `X-Bloomcast-Template: id@version` for a stored template.
- **Errors**: JSON `{"code", "message", "errors"?, "warnings"?}`; template diagnostics carry their `location`.

  | Status | `code` | When |
  |---|---|---|
  | 400 | `BAD_REQUEST` | malformed JSON/base64/fields, unknown `engine` |
  | 401 | `UNAUTHORIZED` | API key set and `Authorization: Bearer` missing or wrong |
  | 404 | `NOT_FOUND` | no such stored template or version |
  | 409 | `CONFLICT` | `POST /v1/templates` with an id that is taken |
  | 413 | `TOO_LARGE` | body over the limit |
  | 415 | `UNSUPPORTED_MEDIA_TYPE` | neither JSON nor multipart |
  | 422 | `E…` | template or data errors (E001–E011, strict mode), not a DOCX (E006), bad locale (E010) |
  | 429 | `TOO_MANY_JOBS`, `JOBS_MEMORY_FULL` | `POST /v1/jobs` while the server keeps as many jobs, or as many result bytes, as allowed |
  | 501 | `PDF_UNAVAILABLE` | PDF asked for, no converter configured |
  | 501 | `STORE_UNAVAILABLE` | stored templates used, `BLOOMCAST_TEMPLATE_DIR` not set |
  | 502 | `CONVERTER_FAILED` | Gotenberg failed or is unreachable |
  | 504 | `TIMEOUT` | over the time limit (render + conversion) |
- `POST /v1/lint` takes the same template forms and answers `200 {"ok", "errors", "warnings"}`; with `data`, the data is checked against the template too (`templates.md` §10; `options.strict` makes its problems errors). Its warnings include W201 for each feature a configured PDF backend cannot lay out.
- `POST /v1/schema` takes the same template forms and answers `200` with the JSON Schema of the data; template errors are `422` as for render.
- `GET /healthz` → `{"status": "ok", "pdf": ["typst", "libreoffice"]}` (open even with an API key).
- `GET /v1/stats` → `{"uptime_secs": 3600, "pdf": {"typst": 40, "libreoffice": 3}, "pdf_failed": 0, "fallbacks": {"typst": {"total": 3, "features": {"frames": 2, "charts": 1}, "errors": 0}}}`: PDFs made per backend since the server started, and each time `engine=auto` passed a backend over, counted per feature it could not lay out (the W201 names, or `xlsx`/`pptx` for an input it does not take); `errors` counts backends passed over for another reason (time limit, failure). The counts say which Typst gaps to close first ([ADR 0007](../../adr/0007-drop-libreoffice.md)). In memory, reset on restart; behind the API key like the other `/v1` routes.
- **Configuration** (environment): `BLOOMCAST_ADDR` (`0.0.0.0:8080`), `BLOOMCAST_GOTENBERG_URL` (unset: no LibreOffice), `BLOOMCAST_FONT_DIR` (unset: no Typst; the server image sets it; both unset: PDF disabled), `BLOOMCAST_AUTO_ORDER` (`typst,libreoffice`), `BLOOMCAST_MAX_BODY_MB` (50), `BLOOMCAST_TIMEOUT_SECS` (60), `BLOOMCAST_API_KEY` (unset: open; a warning is logged), `BLOOMCAST_TEMPLATE_DIR` (unset: no stored templates; the server image sets `/var/lib/bloomcast/templates`, a volume in `docker/compose.yaml`), `BLOOMCAST_ALLOW_ANONYMOUS` (`0`), `BLOOMCAST_JOB_TTL_SECS`, `BLOOMCAST_JOB_MAX`, `BLOOMCAST_JOB_MAX_ITEMS`, `BLOOMCAST_JOB_MAX_BYTES`, `BLOOMCAST_WEBHOOK_HOSTS`, `BLOOMCAST_WEBHOOK_SECRET` (§Batch). With `BLOOMCAST_TEMPLATE_DIR` set, the server refuses to start without `BLOOMCAST_API_KEY`, since anyone who reaches it could replace or delete the stored templates; `BLOOMCAST_ALLOW_ANONYMOUS=1` runs it open on purpose (a private network, local tries; a warning is logged). Renders run on the blocking pool, at most one per CPU at a time. The server uses mimalloc; `MIMALLOC_PURGE_DELAY=0` returns freed memory to the system at once, for containers with little memory (see [Testing](../testing#benchmarks)). Images must be inline (`{"data": …}`): the server has no image resolver yet.
- `docker compose -f docker/compose.yaml up --build` (or `podman compose`) starts the server alone, with Carlito, Caladea, Liberation and Noto fonts for Typst. It listens on `127.0.0.1:8080` only and sets `BLOOMCAST_ALLOW_ANONYMOUS=1` for local use; to serve other machines, set `BLOOMCAST_API_KEY` (e.g. `BLOOMCAST_API_KEY=… docker compose …`), drop the anonymous flag and publish the port more widely. `docker compose -f docker/compose.yaml -f docker/compose.libreoffice.yaml up -d` adds Gotenberg (LibreOffice, same fonts) for documents, spreadsheets and presentations outside the Typst subset; Gotenberg is not published outside the compose network.

### Templates
| Method | Path | Description |
|---|---|---|
| `GET` | `/v1/templates` | Every template with its latest version |
| `POST` | `/v1/templates` | Store a new template (version 1): JSON `{"id"?, "inline"}` or multipart `id` + `template` file. Answers `201` with `id`, `version`, `sha256`, `size`, `created`, `kind` (`document`, `spreadsheet` or `presentation`), `lint` and `schema`, and `Location` |
| `GET` | `/v1/templates/{id}` | `{"id", "latest", "versions": [{version, sha256, size, created, kind}]}` (`kind` is missing for versions stored before it was recorded) |
| `PUT` | `/v1/templates/{id}` | Store the next version (`201`); the same bytes as the latest store nothing (`200`, `"unchanged": true`) |
| `GET` | `/v1/templates/{id}/schema?version=` | JSON Schema of the data |
| `GET` | `/v1/templates/{id}/file?version=` | The file as uploaded, with the content type and extension of its kind (`ETag` = SHA-256) |
| `DELETE` | `/v1/templates/{id}` | Delete the template and all its versions (`204`) |
| `POST` | `/v1/lint` | Lint a template without storing it |

Available when `BLOOMCAST_TEMPLATE_DIR` is set (otherwise `501 STORE_UNAVAILABLE`):
- `{{> name}}` in a template (stored or inline) is the latest version of the stored template `name`; a cached compiled template is compiled again once one of its sub-templates has a new version. Upload sub-templates before the templates that use them; deleting one makes those fail with E012.
- An upload is compiled first: a template with errors is refused (`422`, as for a render) and nothing is stored. Without an `id`, one is made from the content (`t-` + 12 hex digits of its SHA-256); `POST` with an id that exists is `409`.
- Ids are names, not paths: letters, digits, `.`, `_`, `-`, starting with a letter or digit, at most 64 characters (`400` otherwise).
- On disk: `<dir>/<id>/<n>.docx` and `<n>.json` (metadata), written to a temporary name and renamed, so a half-written version is never seen; versions never change once written. Several server instances may share the folder for reading; uploads should go to one instance (version numbers are taken under an in-process lock).
- Compiled templates (stored or inline) are cached in memory by SHA-256 + locale + `strip_comments` (least recently used out; at most 256 templates or 256 MiB of template files), so rendering the same template again skips compiling.
- `GET /openapi.json` serves the OpenAPI 3.1 description of every route (`crates/server/src/openapi.json`, written by hand and checked against the routes by a test, rather than generated with `utoipa`).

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
- Synchronous: returns the file (`application/pdf` or docx), headers `X-Bloomcast-Engine`, `X-Bloomcast-Warnings`.
- `strip_comments`: remove the template's comments from the output (see W104). Default `true`.
- Errors: `422` with a list of errors with locations (format in `templates.md` §9).

### Batch / async
Available (ADR 0006): one template, many data items, rendered in the background.
```http
POST /v1/jobs
{ "template": {"inline": "<base64>"} | {"id": "...", "version": 2},
  "items": [ {data...}, ... ], "output": "pdf",
  "options": {...}, "webhook": "https://hooks.example.com/bloomcast" }
```
- The template is loaded and compiled before the answer: template errors (422), a bad engine, too many items or a webhook host that is not allowed (400) fail at once. Otherwise `202` with the job status and `Location: /v1/jobs/{id}`.
- Items render one after another with the same render permits as `/v1/render`, each within the request time limit; a failed item (bad data in strict mode, a converter error) does not stop the others.
- `GET /v1/jobs/{id}`: `status` (`running`/`done`), `total`, `succeeded`, `failed`, and per item `status`, `engine`, `warnings`, `url` or `error`; once done, `finished`, `expires`, `result_url`.
- `GET /v1/jobs/{id}/items/{n}`: one file (409 while pending; a failed item answers its error). `GET /v1/jobs/{id}/result`: a ZIP of the files made (`0.pdf`, `1.pdf`…, zero-padded) and `job.json`. `DELETE /v1/jobs/{id}`: forget it (a running job stops after its current item).
- Webhook: when the job ends, `POST` of the final status as JSON, with `X-Bloomcast-Job` and, if `BLOOMCAST_WEBHOOK_SECRET` is set, `X-Bloomcast-Signature: sha256=<hex HMAC-SHA256 of the body>`; up to 3 attempts, redirects not followed, no proxy. The job status shows `webhook.status` (`pending`/`delivered`/`failed`), `attempts` and, after a failed attempt, `error`.
- Webhooks are off unless `BLOOMCAST_WEBHOOK_HOSTS` lists what they may call, comma-separated:
  - `hooks.example.com` allows that host on the scheme's default port (80 for `http`, 443 for `https`); `hooks.example.com:8443` allows that port only.
  - A host name is resolved before each attempt and refused, without further attempts, when any address it resolves to is loopback, private (10/8, 172.16/12, 192.168/16, 100.64/10), link-local (169.254/16, fe80::/10), unique-local (fc00::/7), unspecified or broadcast; the call then goes to the addresses checked, so a second DNS answer cannot send it elsewhere.
  - An IP literal (`10.0.0.5`, `127.0.0.1:9000`, `[fd00::1]:8443`) allows that address, internal or not: list a receiver on an internal network (or a local test receiver) this way.
  - `*` allows any host and port and turns the address check off: internal hosts and cloud metadata addresses become reachable.
- Jobs live in memory: lost on restart, kept `BLOOMCAST_JOB_TTL_SECS` (1 h) after they end, at most `BLOOMCAST_JOB_MAX` (100) jobs, `BLOOMCAST_JOB_MAX_ITEMS` (1000) items each, and `BLOOMCAST_JOB_MAX_BYTES` (1 GiB) of results across all jobs. A new job is refused with `429` (`TOO_MANY_JOBS`, or `JOBS_MEMORY_FULL` once the results fill the budget); an item whose result would take the total past the budget fails with `JOBS_MEMORY_FULL` (429) and the job goes on. Deleted and expired jobs free their bytes. Job ids are 128 random bits from the operating system. Merging the items into one PDF is not offered.

### Other
- `GET /healthz`; `GET /v1/stats` (PDF backend and fallback counters, JSON). Prometheus metrics (`GET /metrics`) are planned, not built.
- Auth: API key (`Authorization: Bearer` header), can be disabled for internal use.
- OpenAPI 3.1 at `GET /openapi.json` (see §Templates).

## In-process SDKs

The same engine in five languages, with the same API and byte-identical output. PDF output needs the server (or `bloomcast-convert`/`bloomcast-typst` in Rust).

| Language | Install |
|---|---|
| Rust | `cargo add bloomcast-core@0.1.0-alpha.6` |
| Node 22+ | `npm install @bloomcast/node@next` |
| Python 3.10+ | `pip install --pre bloomcast` |
| Java 8+ | the jar from the [GitHub release](https://github.com/duongbinh2k1/bloomcast/releases), below |
| Browser (WASM) | build it from source, below; see the [playground](../demo) |

### Rust
The engine itself, [`bloomcast-core`](https://crates.io/crates/bloomcast-core) on crates.io:
```toml
[dependencies]
bloomcast-core = "0.1.0-alpha.6"
serde_json = "1"
```
```rust
use bloomcast_core::{Engine, Options};

let engine = Engine::new(Options { locale: "vi-VN".into(), ..Options::default() });
let template = engine.compile(&std::fs::read("contract.docx")?)?;   // CoreError on template errors
let data = serde_json::json!({ "contract_no": "HD-2026-015" });
let out = engine.render(&template, &data)?;
std::fs::write("out.docx", &out.document)?;                         // out.diagnostics: W101/W102
let problems = engine.validate(&template, &data);                    // data checks without rendering
let schema = template.schema();                                      // JSON Schema of the data
```
- `bloomcast-core` does no file or network I/O and builds for `wasm32`. `Options` also takes host formatters (`with_formatter`), an image resolver (`with_image_resolver`) and sub-templates (`with_partials`).
- A `CompiledTemplate` is `Send + Sync` and serializable: compile once, render from any thread. PDF output is in `bloomcast-convert` and `bloomcast-typst` (see [PDF output](pdf)).

### Node
Available (`bindings/node`, `npm install @bloomcast/node@next`, types in `index.d.ts`):
```ts
import { Engine, BloomcastError } from "@bloomcast/node";
const engine = new Engine({ locale: "vi-VN", strict: false, stripComments: true });
const tpl = engine.compile(await fs.readFile("contract.docx")); // throws BloomcastError on template errors
console.log(tpl.lint());                                         // { ok, errors, warnings }
console.log(tpl.lint(data));                                     // + data problems (W101/W102)
const schema = tpl.schema();                                     // JSON Schema of the data
const docx: Buffer = tpl.render({ contract_no: "HD-2026-015", items: [...] });
const { docx: out, warnings } = tpl.renderWithReport(data);
const viaPool: Buffer = await tpl.renderAsync(data);             // libuv thread pool
engine.lint(buffer);                                             // report without throwing
```
- `BloomcastError` has `code` (first error code) and `diagnostics` (`{code, message, location}`); data that is not an object throws `TypeError`.
- A compiled template is reusable and safe to render concurrently. Prebuilt binaries: linux x64/arm64 (glibc, musl), macOS x64/arm64, Windows x64.
- Planned: host formatters and image resolvers from JS.

### Python
Available (`bindings/python`, `pip install --pre bloomcast`, PyO3 + maturin, one abi3 wheel per platform for CPython 3.10+; types in `bloomcast/_native.pyi`):
```python
import bloomcast
engine = bloomcast.Engine(locale="vi-VN", strict=False, strip_comments=True)
tpl = engine.compile(open("contract.docx", "rb").read())  # raises bloomcast.BloomcastError on template errors
tpl.lint()                                                 # {"ok", "errors", "warnings"}
tpl.lint(data)                                             # + data problems (W101/W102)
schema = tpl.schema()                                      # JSON Schema of the data
docx: bytes = tpl.render({"contract_no": "HD-2026-015", "signed_on": date.today()})
docx, warnings = tpl.render_with_report(data)
engine.lint(template_bytes)                                # report without raising
```
- Data is a `dict`; besides JSON values it takes `bytes` (image data, sent as base64), `Decimal` (its exact text, for `number`/`money`), `date`/`datetime` (ISO text, for `date`) and tuples. Anything else, non-string keys, NaN, or nesting past 128 levels (a cycle) raises `TypeError`/`ValueError`.
- Rendering releases the GIL: one compiled template renders from several threads at once.
- `BloomcastError` has `code` and `diagnostics`, as in Node.
- Build: `cd bindings/python && maturin develop` (or `maturin build --release`); tests: `python -m unittest discover -s tests`.

### WASM (browsers, Node, workers)
Available (`bindings/wasm`, wasm-bindgen): the same engine with no server and no native module; output is byte-identical to the native engine.
```js
import init, { Engine } from "./pkg/web/bloomcast.js";   // pkg/node/bloomcast.js for Node (CommonJS)
await init();
const tpl = new Engine({ locale: "vi-VN", strict: false }).compile(new Uint8Array(buffer));
const docx /* Uint8Array */ = tpl.render(data);
const { docx: out, warnings } = tpl.renderWithReport(data);
tpl.lint(data); tpl.schema(); new Engine().lint(bytes);
```
- Errors are `Error`s named `BloomcastError` with `code` and `diagnostics`; unknown engine options are E010; data that is not a plain object throws `TypeError`. Images take base64 strings.
- Build without rustup: `podman build -t bloomcast-wasm -f docker/wasm.Dockerfile docker && podman run --rm -v "$PWD":/src -v bloomcast-wasm-target:/target bloomcast-wasm sh docker/wasm.sh` → `bindings/wasm/pkg/{node,web}` (about 1.4 MB of WASM before compression); tests: `node --test "bindings/wasm/test/*.test.mjs"`.
- The [playground](../demo) on the docs site runs this package: a template, its JSON and the filled document side by side, re-rendered as the data changes, with the lint report, the JSON Schema, placeholder data from the schema and the DOCX to download — all in the page, nothing is uploaded (source in `site/.vitepress/theme/demo/`). PDF output still needs a converter (server).

### Java
Available (`bindings/java`, JNI; [ADR 0008](../../adr/0008-java-binding-jni.md)): Java 8 or later, no dependencies, one jar carrying the native library for linux x86_64/aarch64 (glibc 2.17+, so RHEL/CentOS 7 and later), macOS x86_64/aarch64 and Windows x86_64.
```java
import io.github.duongbinh2k1.bloomcast.*;

try (Engine engine = Engine.builder().locale("vi-VN").strict(false).build();
     Template tpl = engine.compile(Files.readAllBytes(path))) { // BloomcastException on template errors
    byte[] docx = tpl.render("{\"contract_no\": \"HD-2026-015\"}");  // JSON text, UTF-8 bytes or a Map
    RenderReport report = tpl.renderWithReport(data);        // getDocument(), getWarnings()
    LintReport lint = tpl.lint(data);                         // isOk(), getErrors(), getWarnings()
    String schema = tpl.schema();                             // JSON Schema, as text
    String format = tpl.getFormat();                          // "docx", "xlsx" or "pptx"
}
LintReport report = new Engine().lint(templateBytes);         // without throwing
```
- Data is a JSON object: text, UTF-8 bytes or a `Map<String, ?>` (`null` means `{}`). Maps take JSON values, lists and arrays, and also `BigDecimal`/`BigInteger` (exact text, for `number`/`money`), `byte[]` (image data, sent as base64), `java.time` values and `Date` (ISO text, for `date`) and enums. Anything else, non-string keys, NaN, or nesting past 128 levels (a cycle) throws `IllegalArgumentException`, as does text that is not a JSON object.
- `BloomcastException` (unchecked) has `getCode()` and `getDiagnostics()` (`Diagnostic`: code, message, location with part, paragraph, table cell and snippet).
- `Engine` and `Template` are thread-safe and `AutoCloseable`. `close()` frees the native memory at once; an object never closed is freed after the garbage collector finds it unreachable. Using a closed object throws `IllegalStateException`; closing twice does nothing; a template keeps working after its engine is closed.
- Loading: the jar extracts the library for the running platform to a temporary file; `-Dbloomcast.library.path=/path/to/libbloomcast_java.so` loads that file instead (for a platform the jar lacks, or a locked-down temporary folder).

**Spring Boot (2 and 3).** Compile once at startup and keep the template as a singleton bean; render from any number of request threads:
```java
@Configuration
class TemplateConfig {
    @Bean(destroyMethod = "close")
    Engine engine() { return Engine.builder().locale("vi-VN").build(); }

    @Bean(destroyMethod = "close")
    Template contract(Engine engine, @Value("classpath:templates/contract.docx") Resource file) throws IOException {
        return engine.compile(StreamUtils.copyToByteArray(file.getInputStream()));
    }
}

@RestController
class ContractController {
    private final Template contract;
    ContractController(Template contract) { this.contract = contract; }

    @PostMapping(value = "/contracts", produces = "application/vnd.openxmlformats-officedocument.wordprocessingml.document")
    byte[] render(@RequestBody Map<String, Object> data) { return contract.render(data); }
}
```
- Speed (Apple M-series, release build, through JNI): the invoice fixture renders in about 0.24 ms (about 4,100 renders a second on one thread, about 19,000 on eight); the 1,000-row table in about 9 ms. Crossing JNI adds one copy of the data and of the output.
- Memory used while rendering is native, outside the Java heap: leave headroom beyond `-Xmx` in containers (a render needs a few times the output's size).
- A render holds no JVM lock, but it pins a virtual thread (Java 21) while it runs. With virtual threads, bound concurrent renders, e.g. with a `Semaphore` of about the CPU count or a fixed pool.
- Not yet: GraalVM native image, a Spring Boot starter, Maven Central (the jar is attached to each GitHub release; `mvn install:install-file` puts it in a local repository). PDF output needs the server's converters.
- Build: `cargo build -p bloomcast-java && sh bindings/java/copy-native.sh debug` then `cd bindings/java && mvn test` (or `mvn package` for the jar, packing every library under `bindings/java/native/`).

### CLI
```
bloomcast lint contract.docx                      # errors/warnings with locations; alias: check
bloomcast lint --format json --deny-warnings contract.docx
bloomcast render -t contract.docx -d data.json -o out.docx
cat data.json | bloomcast render -t contract.docx -d - -o - > out.docx
bloomcast render -t contract.docx -d data.json -o out.docx --strict --locale en-US --image-dir ./images --keep-comments
bloomcast lint contract.docx --data data.json [--strict]   # also check data against the template
bloomcast schema contract.docx > schema.json      # JSON Schema of the data
bloomcast render -t contract.docx -d data.json -o out.pdf --engine typst   # planned (PDF output is refused for now)
```
- `-` reads data from standard input / writes the document to standard output. Warnings go to standard error; on failure no output file is written.
- `lint --format json` prints `{"template", "ok", "errors": [...], "warnings": [...]}`, each diagnostic with `code`, `message` and `location` (`part`, `paragraph`, `table`, `snippet`).
- Exit codes: `0` success, `1` template/data/IO errors (or warnings with `--deny-warnings`), `2` invalid command line.
