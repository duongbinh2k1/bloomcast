# API và SDK

## REST API (bloomcast-server)

### Đã có (v0.1)
`bloomcast-server` (crate `crates/server`) phục vụ `GET /healthz`, `GET /openapi.json`, `POST /v1/render`, `POST /v1/lint`, `POST /v1/schema`, `GET /v1/stats`, các route lưu template và batch job bên dưới. Chưa có endpoint `/metrics`.
- **Request**: JSON có `template.inline` (file .docx dạng base64), `data`, `output` (`docx` mặc định, `pdf`, `pdfa` = PDF/A-2b) và `options` (`strict`, `locale`, `strip_comments`, `engine`: `auto`, `typst` hoặc `libreoffice`); hoặc `multipart/form-data` với file `template` và các trường text `data`, `output`, `options`. Trường lạ → 400. Template lưu sẵn là `template.id` (+ `template.version` tùy chọn, mặc định bản mới nhất) trong JSON, hoặc các trường `template_id`/`template_version` trong multipart; gửi hoặc nó, hoặc template kèm theo.
- **Thành công**: trả file, kèm `Content-Type`, `Content-Disposition`, `X-Bloomcast-Engine` (`bloomcast` với DOCX, tên converter với PDF), `X-Bloomcast-Warnings` (số cảnh báo) và `X-Bloomcast-Warning-Codes` (vd. `W101,W102`), và `X-Bloomcast-Template: id@version` với template lưu sẵn.
- **Lỗi**: JSON `{"code", "message", "errors"?, "warnings"?}`; chẩn đoán của template có `location`.

  | Status | `code` | Khi nào |
  |---|---|---|
  | 400 | `BAD_REQUEST` | JSON/base64/trường sai, `engine` không có |
  | 401 | `UNAUTHORIZED` | có cấu hình API key mà thiếu hoặc sai `Authorization: Bearer` |
  | 404 | `NOT_FOUND` | không có template lưu sẵn hoặc version đó |
  | 409 | `CONFLICT` | `POST /v1/templates` với id đã có |
  | 413 | `TOO_LARGE` | body vượt giới hạn |
  | 415 | `UNSUPPORTED_MEDIA_TYPE` | không phải JSON hay multipart |
  | 422 | `E…` | lỗi template hoặc dữ liệu (E001–E011, chế độ strict), không phải DOCX (E006), locale sai (E010) |
  | 429 | `TOO_MANY_JOBS`, `JOBS_MEMORY_FULL` | `POST /v1/jobs` khi server đã giữ đủ số job, hoặc đủ số byte kết quả, cho phép |
  | 501 | `PDF_UNAVAILABLE` | xin PDF nhưng chưa cấu hình converter |
  | 501 | `STORE_UNAVAILABLE` | dùng template lưu sẵn mà chưa đặt `BLOOMCAST_TEMPLATE_DIR` |
  | 502 | `CONVERTER_FAILED` | Gotenberg lỗi hoặc không kết nối được |
  | 504 | `TIMEOUT` | quá thời gian cho phép (render + chuyển đổi) |
- `POST /v1/lint` nhận template theo cùng các cách trên, trả `200 {"ok", "errors", "warnings"}`; khi có `data`, dữ liệu cũng được kiểm theo template (`templates.md` §10; `options.strict` biến vấn đề thành lỗi). Cảnh báo có thêm W201 cho từng tính năng mà backend PDF đã cấu hình không dàn được.
- `POST /v1/schema` nhận template theo cùng các cách trên, trả `200` kèm JSON Schema của dữ liệu; lỗi template là `422` như khi render.
- `GET /healthz` → `{"status": "ok", "pdf": ["typst", "libreoffice"]}` (không cần API key).
- `GET /v1/stats` → `{"uptime_secs": 3600, "pdf": {"typst": 40, "libreoffice": 3}, "pdf_failed": 0, "fallbacks": {"typst": {"total": 3, "features": {"frames": 2, "charts": 1}, "errors": 0}}}`: số PDF mỗi backend đã tạo từ khi server chạy, và mỗi lần `engine=auto` bỏ qua một backend, đếm theo tính năng nó không dựng được (tên W201, hoặc `xlsx`/`pptx` khi nó không nhận loại file đó); `errors` đếm các lần bỏ qua vì lý do khác (quá giờ, lỗi). Các con số này cho biết nên vá lỗ hổng nào của Typst trước ([ADR 0007](../../adr/0007-drop-libreoffice.md)). Giữ trong bộ nhớ, mất khi khởi động lại; cần API key như các route `/v1` khác.
- **Cấu hình** (biến môi trường): `BLOOMCAST_ADDR` (`0.0.0.0:8080`), `BLOOMCAST_GOTENBERG_URL` (không đặt: không có LibreOffice), `BLOOMCAST_FONT_DIR` (không đặt: không có Typst; image server đặt sẵn; cả hai không đặt: tắt PDF), `BLOOMCAST_AUTO_ORDER` (`typst,libreoffice`), `BLOOMCAST_MAX_BODY_MB` (50), `BLOOMCAST_TIMEOUT_SECS` (60), `BLOOMCAST_API_KEY` (không đặt: mở; có ghi cảnh báo vào log), `BLOOMCAST_TEMPLATE_DIR` (không đặt: không lưu template; image server đặt sẵn `/var/lib/bloomcast/templates`, là volume trong `docker/compose.yaml`), `BLOOMCAST_ALLOW_ANONYMOUS` (`0`), `BLOOMCAST_JOB_TTL_SECS`, `BLOOMCAST_JOB_MAX`, `BLOOMCAST_JOB_MAX_ITEMS`, `BLOOMCAST_JOB_MAX_BYTES`, `BLOOMCAST_WEBHOOK_HOSTS`, `BLOOMCAST_WEBHOOK_SECRET` (§Batch). Khi đặt `BLOOMCAST_TEMPLATE_DIR` mà không có `BLOOMCAST_API_KEY`, server từ chối khởi động, vì ai truy cập được cũng có thể thay hoặc xóa template đã lưu; `BLOOMCAST_ALLOW_ANONYMOUS=1` cố ý chạy mở như vậy (mạng nội bộ, thử trên máy; có ghi cảnh báo vào log). Việc render chạy trên blocking pool, mỗi lúc tối đa một lượt mỗi CPU. Server dùng mimalloc; `MIMALLOC_PURGE_DELAY=0` trả bộ nhớ đã giải phóng về hệ thống ngay, dành cho container ít RAM (xem [Kiểm thử](../testing#benchmark)). Ảnh phải gửi kèm (`{"data": …}`): server chưa có image resolver.
- `docker compose -f docker/compose.yaml up --build` (hoặc `podman compose`) chỉ chạy server, có font Carlito, Caladea, Liberation, Noto cho Typst. Server chỉ nghe ở `127.0.0.1:8080` và đặt `BLOOMCAST_ALLOW_ANONYMOUS=1` để dùng trên máy; muốn phục vụ máy khác thì đặt `BLOOMCAST_API_KEY` (ví dụ `BLOOMCAST_API_KEY=… docker compose …`), bỏ cờ anonymous và mở port rộng hơn. `docker compose -f docker/compose.yaml -f docker/compose.libreoffice.yaml up -d` thêm Gotenberg (LibreOffice, cùng bộ font) để xuất PDF cho văn bản, bảng tính và bản trình chiếu ngoài subset của Typst; Gotenberg không mở ra ngoài mạng compose.

### Template
| Method | Path | Mô tả |
|---|---|---|
| `GET` | `/v1/templates` | Mọi template kèm version mới nhất |
| `POST` | `/v1/templates` | Lưu template mới (version 1): JSON `{"id"?, "inline"}` hoặc multipart `id` + file `template`. Trả `201` với `id`, `version`, `sha256`, `size`, `created`, `kind` (`document`, `spreadsheet` hoặc `presentation`), `lint` và `schema`, kèm `Location` |
| `GET` | `/v1/templates/{id}` | `{"id", "latest", "versions": [{version, sha256, size, created, kind}]}` (không có `kind` với các version lưu trước khi trường này được ghi) |
| `PUT` | `/v1/templates/{id}` | Lưu version tiếp theo (`201`); gửi lại đúng các byte của version mới nhất thì không lưu gì (`200`, `"unchanged": true`) |
| `GET` | `/v1/templates/{id}/schema?version=` | JSON Schema của dữ liệu |
| `GET` | `/v1/templates/{id}/file?version=` | File như lúc upload, với content type và đuôi file theo loại của nó (`ETag` = SHA-256) |
| `DELETE` | `/v1/templates/{id}` | Xóa template cùng mọi version (`204`) |
| `POST` | `/v1/lint` | Lint một template mà không lưu |

Có khi đặt `BLOOMCAST_TEMPLATE_DIR` (không thì `501 STORE_UNAVAILABLE`):
- `{{> ten}}` trong một template (lưu sẵn hay gửi kèm) là version mới nhất của template lưu sẵn `ten`; template đã compile trong cache được compile lại khi một template con của nó có version mới. Upload template con trước các template dùng nó; xóa template con thì các template đó lỗi E012.
- Template upload lên được compile trước: template có lỗi bị từ chối (`422`, như khi render) và không lưu gì. Không có `id` thì id được tạo từ nội dung (`t-` + 12 chữ số hex của SHA-256); `POST` với id đã có là `409`.
- Id là tên, không phải đường dẫn: chữ, số, `.`, `_`, `-`, bắt đầu bằng chữ hoặc số, tối đa 64 ký tự (sai thì `400`).
- Trên đĩa: `<dir>/<id>/<n>.docx` và `<n>.json` (metadata), ghi ra tên tạm rồi đổi tên, nên không bao giờ thấy version ghi dở; version đã ghi thì không đổi nữa. Nhiều instance server có thể dùng chung thư mục để đọc; việc upload nên đi qua một instance (số version được cấp dưới khóa trong tiến trình).
- Template đã compile (lưu sẵn hay gửi kèm) được giữ trong bộ nhớ theo SHA-256 + locale + `strip_comments` (bỏ cái lâu không dùng nhất trước; tối đa 256 template hoặc 256 MiB file template), nên render lại cùng template thì không phải compile lại.
- `GET /openapi.json` trả mô tả OpenAPI 3.1 của mọi route (`crates/server/src/openapi.json`, viết tay và được một test đối chiếu với các route, thay vì sinh bằng `utoipa`).

### Render
```http
POST /v1/render
Content-Type: application/json

{
  "template": { "id": "hop-dong-mua-ban", "version": 3 },   // hoặc "inline": "<base64>"
  "data": { ... },
  "output": "pdf",               // docx | pdf | pdfa
  "options": { "strict": false, "locale": "vi-VN", "engine": "auto", "strip_comments": true }   // engine: auto | typst | libreoffice | graph
}
```
- Đồng bộ: trả file (`application/pdf` hoặc docx), header `X-Bloomcast-Engine`, `X-Bloomcast-Warnings`.
- `strip_comments`: xóa comment của template khỏi output (xem W104). Mặc định `true`.
- Lỗi: `422` kèm danh sách lỗi có vị trí (định dạng ở `templates.md` §9).

### Batch / bất đồng bộ
Đã có (ADR 0006): một template, nhiều mục dữ liệu, render ở nền.
```http
POST /v1/jobs
{ "template": {"inline": "<base64>"} | {"id": "...", "version": 2},
  "items": [ {data...}, ... ], "output": "pdf",
  "options": {...}, "webhook": "https://hooks.example.com/bloomcast" }
```
- Template được tải và biên dịch trước khi trả lời: lỗi template (422), engine sai, quá nhiều mục hay host webhook không được phép (400) báo ngay. Nếu không thì `202` kèm trạng thái job và `Location: /v1/jobs/{id}`.
- Các mục render lần lượt, dùng chung quyền render với `/v1/render`, mỗi mục trong giới hạn thời gian của request; một mục lỗi (dữ liệu sai ở chế độ strict, converter lỗi) không dừng các mục khác.
- `GET /v1/jobs/{id}`: `status` (`running`/`done`), `total`, `succeeded`, `failed`, và từng mục có `status`, `engine`, `warnings`, `url` hoặc `error`; khi xong có thêm `finished`, `expires`, `result_url`.
- `GET /v1/jobs/{id}/items/{n}`: một file (409 khi chưa xong; mục lỗi trả lại lỗi của nó). `GET /v1/jobs/{id}/result`: ZIP các file đã tạo (`0.pdf`, `1.pdf`…, thêm số 0 đằng trước) và `job.json`. `DELETE /v1/jobs/{id}`: xóa job (job đang chạy dừng sau mục hiện tại).
- Webhook: khi job xong, `POST` trạng thái cuối dạng JSON, kèm `X-Bloomcast-Job` và, nếu đặt `BLOOMCAST_WEBHOOK_SECRET`, `X-Bloomcast-Signature: sha256=<HMAC-SHA256 hex của body>`; thử tối đa 3 lần, không đi theo chuyển hướng, không qua proxy. Trạng thái job có `webhook.status` (`pending`/`delivered`/`failed`), `attempts` và, sau một lần gửi lỗi, `error`.
- Webhook tắt cho tới khi `BLOOMCAST_WEBHOOK_HOSTS` liệt kê nơi được gọi, cách nhau bằng dấu phẩy:
  - `hooks.example.com` cho phép host đó ở port mặc định của scheme (80 với `http`, 443 với `https`); `hooks.example.com:8443` chỉ cho phép port đó.
  - Tên host được phân giải trước mỗi lần gửi và bị từ chối, không thử lại, khi có địa chỉ nào là loopback, private (10/8, 172.16/12, 192.168/16, 100.64/10), link-local (169.254/16, fe80::/10), unique-local (fc00::/7), unspecified hoặc broadcast; request sau đó đi tới đúng các địa chỉ đã kiểm, nên câu trả lời DNS thứ hai không đưa nó đi nơi khác được.
  - Địa chỉ IP viết thẳng (`10.0.0.5`, `127.0.0.1:9000`, `[fd00::1]:8443`) cho phép địa chỉ đó, dù là nội bộ: liệt kê bên nhận trong mạng nội bộ (hay bên nhận thử trên máy) theo cách này.
  - `*` cho phép mọi host và port, và tắt việc kiểm địa chỉ: host nội bộ và địa chỉ metadata của cloud đều gọi được.
- Job nằm trong bộ nhớ: mất khi khởi động lại, giữ `BLOOMCAST_JOB_TTL_SECS` (1 giờ) sau khi xong, tối đa `BLOOMCAST_JOB_MAX` (100) job, `BLOOMCAST_JOB_MAX_ITEMS` (1000) mục mỗi job, và `BLOOMCAST_JOB_MAX_BYTES` (1 GiB) kết quả cho mọi job cộng lại. Job mới bị từ chối với `429` (`TOO_MANY_JOBS`, hoặc `JOBS_MEMORY_FULL` khi kết quả đã đầy ngân sách); mục nào có kết quả làm tổng vượt ngân sách thì lỗi `JOBS_MEMORY_FULL` (429) và job vẫn chạy tiếp. Job đã xóa hoặc hết hạn trả lại số byte của nó. Id job là 128 bit ngẫu nhiên từ hệ điều hành. Chưa có gộp các mục thành một PDF.

### Khác
- `GET /healthz`; `GET /v1/stats` (bộ đếm backend PDF và số lần chuyển, dạng JSON). Metrics Prometheus (`GET /metrics`) mới là dự kiến, chưa làm.
- Auth: API key (header `Authorization: Bearer`), tắt được khi chạy nội bộ.
- OpenAPI 3.1 tại `GET /openapi.json` (xem §Template).

## SDK in-process

Cùng một engine cho năm ngôn ngữ, cùng API và kết quả giống hệt từng byte. Xuất PDF cần server (hoặc `bloomcast-convert`/`bloomcast-typst` trong Rust).

| Ngôn ngữ | Cài đặt |
|---|---|
| Rust | `cargo add bloomcast-core@0.1.0-alpha.6` |
| Node 22+ | `npm install @bloomcast/node@next` |
| Python 3.10+ | `pip install --pre bloomcast` |
| Java 8+ | jar trong [bản phát hành trên GitHub](https://github.com/duongbinh2k1/bloomcast/releases), bên dưới |
| Trình duyệt (WASM) | build từ mã nguồn, bên dưới; xem [trang dùng thử](../demo) |

### Rust
Chính engine, [`bloomcast-core`](https://crates.io/crates/bloomcast-core) trên crates.io:
```toml
[dependencies]
bloomcast-core = "0.1.0-alpha.6"
serde_json = "1"
```
```rust
use bloomcast_core::{Engine, Options};

let engine = Engine::new(Options { locale: "vi-VN".into(), ..Options::default() });
let template = engine.compile(&std::fs::read("contract.docx")?)?;   // CoreError nếu template có lỗi
let data = serde_json::json!({ "contract_no": "HD-2026-015" });
let out = engine.render(&template, &data)?;
std::fs::write("out.docx", &out.document)?;                         // out.diagnostics: W101/W102
let problems = engine.validate(&template, &data);                    // kiểm tra dữ liệu, không render
let schema = template.schema();                                      // JSON Schema của dữ liệu
```
- `bloomcast-core` không đọc file hay gọi mạng và build được cho `wasm32`. `Options` nhận thêm formatter của ứng dụng (`with_formatter`), bộ lấy ảnh (`with_image_resolver`) và template con (`with_partials`).
- `CompiledTemplate` là `Send + Sync` và serialize được: compile một lần, render từ bất kỳ thread nào. Xuất PDF nằm ở `bloomcast-convert` và `bloomcast-typst` (xem [Xuất PDF](pdf)).

### Node
Đã có (`bindings/node`, `npm install @bloomcast/node@next`, kiểu trong `index.d.ts`):
```ts
import { Engine, BloomcastError } from "@bloomcast/node";
const engine = new Engine({ locale: "vi-VN", strict: false, stripComments: true });
const tpl = engine.compile(await fs.readFile("hop-dong.docx")); // ném BloomcastError khi template lỗi
console.log(tpl.lint());                                        // { ok, errors, warnings }
console.log(tpl.lint(data));                                    // + vấn đề của dữ liệu (W101/W102)
const schema = tpl.schema();                                    // JSON Schema của dữ liệu
const docx: Buffer = tpl.render({ so_hop_dong: "HD-2026-015", items: [...] });
const { docx: out, warnings } = tpl.renderWithReport(data);
const viaPool: Buffer = await tpl.renderAsync(data);            // chạy trên thread pool của libuv
engine.lint(buffer);                                            // báo cáo, không ném lỗi
```
- `BloomcastError` có `code` (mã lỗi đầu tiên) và `diagnostics` (`{code, message, location}`); dữ liệu không phải object thì ném `TypeError`.
- Template đã compile dùng lại được và render song song an toàn. Binary dựng sẵn: linux x64/arm64 (glibc, musl), macOS x64/arm64, Windows x64.
- Dự kiến: formatter và image resolver viết bằng JS.

### Python
Đã có (`bindings/python`, `pip install --pre bloomcast`, PyO3 + maturin, mỗi nền tảng một wheel abi3 cho CPython 3.10+; kiểu trong `bloomcast/_native.pyi`):
```python
import bloomcast
engine = bloomcast.Engine(locale="vi-VN", strict=False, strip_comments=True)
tpl = engine.compile(open("hop-dong.docx", "rb").read())  # ném bloomcast.BloomcastError khi template lỗi
tpl.lint()                                                # {"ok", "errors", "warnings"}
tpl.lint(data)                                            # + vấn đề của dữ liệu (W101/W102)
schema = tpl.schema()                                     # JSON Schema của dữ liệu
docx: bytes = tpl.render({"so_hop_dong": "HD-2026-015", "ngay_ky": date.today()})
docx, warnings = tpl.render_with_report(data)
engine.lint(template_bytes)                               # báo cáo, không ném lỗi
```
- Dữ liệu là `dict`; ngoài các giá trị JSON còn nhận `bytes` (dữ liệu ảnh, gửi dạng base64), `Decimal` (giữ nguyên chữ số, cho `number`/`money`), `date`/`datetime` (chuỗi ISO, cho `date`) và tuple. Kiểu khác, khóa không phải chuỗi, NaN, hoặc lồng quá 128 cấp (vòng lặp) thì ném `TypeError`/`ValueError`.
- Khi render, binding nhả GIL: một template đã compile render được từ nhiều luồng cùng lúc.
- `BloomcastError` có `code` và `diagnostics`, như bản Node.
- Build: `cd bindings/python && maturin develop` (hoặc `maturin build --release`); test: `python -m unittest discover -s tests`.

### WASM (trình duyệt, Node, worker)
Đã có (`bindings/wasm`, wasm-bindgen): cùng engine, không cần server hay module native; kết quả giống hệt từng byte với engine native.
```js
import init, { Engine } from "./pkg/web/bloomcast.js";   // pkg/node/bloomcast.js cho Node (CommonJS)
await init();
const tpl = new Engine({ locale: "vi-VN", strict: false }).compile(new Uint8Array(buffer));
const docx /* Uint8Array */ = tpl.render(data);
const { docx: out, warnings } = tpl.renderWithReport(data);
tpl.lint(data); tpl.schema(); new Engine().lint(bytes);
```
- Lỗi là `Error` tên `BloomcastError` có `code` và `diagnostics`; tùy chọn engine không biết thì báo E010; dữ liệu không phải object thường thì ném `TypeError`. Ảnh nhận chuỗi base64.
- Build không cần rustup: `podman build -t bloomcast-wasm -f docker/wasm.Dockerfile docker && podman run --rm -v "$PWD":/src -v bloomcast-wasm-target:/target bloomcast-wasm sh docker/wasm.sh` → `bindings/wasm/pkg/{node,web}` (khoảng 1,4 MB WASM trước khi nén); test: `node --test "bindings/wasm/test/*.test.mjs"`.
- Trang [dùng thử](../demo) trên docs site chạy chính gói này: template, JSON và văn bản đã điền đặt cạnh nhau, render lại ngay khi sửa dữ liệu, kèm báo cáo lint, JSON Schema, dữ liệu mẫu từ schema và nút tải DOCX — tất cả chạy trong trang, không tải gì lên (mã nguồn ở `site/.vitepress/theme/demo/`). Muốn ra PDF vẫn cần converter (server).

### Java
Đã có (`bindings/java`, JNI; [ADR 0008](../../adr/0008-java-binding-jni.md)): Java 8 trở lên, không phụ thuộc thư viện nào, một jar chứa thư viện native cho linux x86_64/aarch64 (glibc 2.17+, tức RHEL/CentOS 7 trở lên), macOS x86_64/aarch64 và Windows x86_64.
```java
import io.github.duongbinh2k1.bloomcast.*;

try (Engine engine = Engine.builder().locale("vi-VN").strict(false).build();
     Template tpl = engine.compile(Files.readAllBytes(path))) { // BloomcastException khi template có lỗi
    byte[] docx = tpl.render("{\"so_hop_dong\": \"HD-2026-015\"}");  // chuỗi JSON, byte UTF-8 hoặc Map
    RenderReport report = tpl.renderWithReport(data);         // getDocument(), getWarnings()
    LintReport lint = tpl.lint(data);                          // isOk(), getErrors(), getWarnings()
    String schema = tpl.schema();                              // JSON Schema, dạng chuỗi
    String format = tpl.getFormat();                           // "docx", "xlsx" hoặc "pptx"
}
LintReport report = new Engine().lint(templateBytes);          // không ném lỗi
```
- Dữ liệu là một object JSON: chuỗi, byte UTF-8 hoặc `Map<String, ?>` (`null` nghĩa là `{}`). Map nhận các giá trị JSON, list và mảng, thêm `BigDecimal`/`BigInteger` (giữ chính xác dạng chữ, cho `number`/`money`), `byte[]` (dữ liệu ảnh, gửi dạng base64), giá trị `java.time` và `Date` (chuỗi ISO, cho `date`) và enum. Kiểu khác, khóa không phải chuỗi, NaN, hoặc lồng quá 128 cấp (vòng lặp tham chiếu) ném `IllegalArgumentException`; chuỗi không phải object JSON cũng vậy.
- `BloomcastException` (unchecked) có `getCode()` và `getDiagnostics()` (`Diagnostic`: mã, thông điệp, vị trí gồm part, đoạn, ô bảng và đoạn trích).
- `Engine` và `Template` an toàn khi dùng từ nhiều thread và là `AutoCloseable`. `close()` giải phóng bộ nhớ native ngay; object không đóng sẽ được giải phóng sau khi garbage collector thấy nó không còn được dùng. Dùng object đã đóng ném `IllegalStateException`; đóng hai lần không sao; template vẫn chạy sau khi engine của nó đã đóng.
- Nạp thư viện: jar giải nén thư viện đúng nền tảng ra một file tạm; `-Dbloomcast.library.path=/duong/dan/libbloomcast_java.so` nạp file đó thay thế (cho nền tảng jar không có, hoặc khi thư mục tạm bị khóa).

**Spring Boot (2 và 3).** Compile một lần lúc khởi động, giữ template làm bean singleton; render từ bao nhiêu thread request cũng được:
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
- Tốc độ (Apple M-series, bản release, qua JNI): fixture hóa đơn render mất khoảng 0,24 ms (khoảng 4.100 lần mỗi giây trên một thread, khoảng 19.000 trên tám); bảng 1.000 dòng khoảng 9 ms. Đi qua JNI tốn thêm một lần chép dữ liệu và kết quả.
- Bộ nhớ dùng khi render là bộ nhớ native, nằm ngoài heap Java: trong container cần chừa dư ngoài `-Xmx` (một lần render cần vài lần kích thước file kết quả).
- Render không giữ khóa nào của JVM, nhưng ghim (pin) virtual thread (Java 21) trong lúc chạy. Khi dùng virtual thread, nên giới hạn số render đồng thời, ví dụ bằng `Semaphore` cỡ số CPU hoặc một pool cố định.
- Chưa có: GraalVM native image, starter Spring Boot, Maven Central (jar được đính kèm mỗi bản phát hành trên GitHub; `mvn install:install-file` đưa nó vào repository cục bộ). Muốn ra PDF vẫn cần converter của server.
- Build: `cargo build -p bloomcast-java && sh bindings/java/copy-native.sh debug` rồi `cd bindings/java && mvn test` (hoặc `mvn package` để ra jar, gói mọi thư viện trong `bindings/java/native/`).

### CLI
```
bloomcast lint hop-dong.docx                      # lỗi/cảnh báo kèm vị trí; tên khác: check
bloomcast lint --format json --deny-warnings hop-dong.docx
bloomcast render -t hop-dong.docx -d data.json -o out.docx
cat data.json | bloomcast render -t hop-dong.docx -d - -o - > out.docx
bloomcast render -t hop-dong.docx -d data.json -o out.docx --strict --locale en-US --image-dir ./images --keep-comments
bloomcast lint hop-dong.docx --data data.json [--strict]   # kiểm cả dữ liệu theo template
bloomcast schema hop-dong.docx > schema.json      # JSON Schema của dữ liệu
bloomcast render -t hop-dong.docx -d data.json -o out.pdf --engine typst   # dự kiến (hiện từ chối xuất PDF)
```
- `-` đọc dữ liệu từ standard input / ghi tài liệu ra standard output. Cảnh báo in ra standard error; khi lỗi thì không ghi file output.
- `lint --format json` in `{"template", "ok", "errors": [...], "warnings": [...]}`, mỗi chẩn đoán có `code`, `message` và `location` (`part`, `paragraph`, `table`, `snippet`).
- Mã thoát: `0` thành công, `1` lỗi template/dữ liệu/IO (hoặc có cảnh báo khi dùng `--deny-warnings`), `2` dòng lệnh sai.
