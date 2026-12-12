# 07 — API & SDK

> English (bản gốc): [../07-api.md](../07-api.md)

## REST API (docgen-server)

### Template
| Method | Path | Mô tả |
|---|---|---|
| `POST` | `/v1/templates` | Upload template (multipart). Trả `id`, `version`, lint report, schema |
| `GET` | `/v1/templates/{id}` | Thông tin + các version |
| `PUT` | `/v1/templates/{id}` | Upload version mới |
| `GET` | `/v1/templates/{id}/schema?version=` | JSON Schema của dữ liệu |
| `POST` | `/v1/lint` | Lint một file template không lưu |
| `DELETE` | `/v1/templates/{id}` | Xóa |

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
- Đồng bộ: trả file (`application/pdf` hoặc docx), header `X-Docgen-Engine`, `X-Docgen-Warnings`.
- `strip_comments`: xóa comment của template khỏi output (xem W104). Mặc định `true`.
- Lỗi: `422` kèm danh sách lỗi có vị trí (định dạng ở `04-template-syntax.md` §9).

### Batch / bất đồng bộ
```http
POST /v1/jobs
{ "template": {...}, "items": [ {data...}, ... ], "output": "pdf",
  "merge": false, "webhook": "https://..." }
```
→ `202 { "job_id": "..." }`; `GET /v1/jobs/{id}`; kết quả tải qua link có hạn hoặc gửi webhook.

### Khác
- `GET /healthz`, `GET /metrics` (Prometheus).
- Auth: API key (header `Authorization: Bearer`), tắt được khi chạy nội bộ.
- OpenAPI spec sinh tự động (`utoipa`).

## SDK in-process

### Node
```ts
import { Engine } from "@docgen/node";
const engine = new Engine({ locale: "vi-VN" });
const tpl = engine.compile(await fs.readFile("hop-dong.docx"));
console.log(tpl.lint(), tpl.schema());
const docx: Buffer = tpl.render({ so_hop_dong: "HD-2026-015", items: [...] });
```

### Python
```python
from docgen import Engine
tpl = Engine(locale="vi-VN").compile(open("hop-dong.docx", "rb").read())
docx = tpl.render({"so_hop_dong": "HD-2026-015"})
```

### Java (qua WASM hoặc client REST)
> Runtime WASM thuần Java: Chicory đã ra 1.0 và đổi tên thành **Endive** (dự án của Bytecode Alliance). Chế độ interpreter chậm; AOT (Wasm → bytecode JVM, có plugin Maven sinh lúc build) nhanh hơn nhiều nhưng vẫn gắn nhãn experimental. Phải đo trong spike trước khi hứa hỗ trợ (Q5).
```java
DocGen engine = DocGen.create();
byte[] docx = engine.compile(templateBytes).render(jsonString);

DocGenClient client = new DocGenClient("http://docgen:8080");
byte[] pdf = client.render(RenderRequest.of("hop-dong-mua-ban", data, Format.PDF));
```

### CLI
```
docgen lint hop-dong.docx                      # lỗi/cảnh báo kèm vị trí; tên khác: check
docgen lint --format json --deny-warnings hop-dong.docx
docgen render -t hop-dong.docx -d data.json -o out.docx
cat data.json | docgen render -t hop-dong.docx -d - -o - > out.docx
docgen render -t hop-dong.docx -d data.json -o out.docx --strict --locale en-US --image-dir ./images --keep-comments
docgen schema hop-dong.docx > schema.json      # dự kiến
docgen render -t hop-dong.docx -d data.json -o out.pdf --engine typst   # dự kiến (hiện từ chối xuất PDF)
```
- `-` đọc dữ liệu từ standard input / ghi tài liệu ra standard output. Cảnh báo in ra standard error; khi lỗi thì không ghi file output.
- `lint --format json` in `{"template", "ok", "errors": [...], "warnings": [...]}`, mỗi chẩn đoán có `code`, `message` và `location` (`part`, `paragraph`, `table`, `snippet`).
- Mã thoát: `0` thành công, `1` lỗi template/dữ liệu/IO (hoặc có cảnh báo khi dùng `--deny-warnings`), `2` dòng lệnh sai.
