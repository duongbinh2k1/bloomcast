# 03 — Kiến trúc

> English (bản gốc): [../03-architecture.md](../03-architecture.md)

## Tổng quan

```mermaid
flowchart TB
  subgraph Clients
    B[Bindings in-process<br/>Node · Python · Java · WASM]
    S[bloomcast-server<br/>REST · queue · webhook]
  end
  subgraph Core["bloomcast-core (Rust)"]
    P[Parser / Compiler<br/>IR + cache]
    R[Renderer<br/>điền data]
    L[Linter<br/>lỗi + JSON Schema]
    F[Formatters<br/>tiền, ngày, số→chữ VN]
  end
  subgraph Convert["bloomcast-convert (trait Converter)"]
    T[Typst<br/>safe subset, nhanh]
    LO[LibreOffice / Gotenberg<br/>dự phòng]
    G[Graph / Aspose<br/>plugin]
  end
  B --> Core
  S --> Core
  Core -->|DOCX/XLSX/PPTX| Convert
  Convert --> PDF[PDF / PDF/A]
```

## Các tầng

### 1. bloomcast-core (Rust, không I/O mạng)
- **Parser/Compiler**: giải nén OOXML, chuẩn hóa run, tìm tag, dựng cây tag, xác định phạm vi (scope) của từng khối → **IR**. IR được serialize/cache theo hash template.
- **Renderer**: nhận IR + dữ liệu JSON → ghi lại các part XML → nén thành DOCX. Streaming, không dựng DOM toàn bộ.
- **Linter**: kiểm tra tag (đóng/mở, tên formatter, cú pháp), phát hiện tính năng Word ngoài safe subset, sinh **JSON Schema** của dữ liệu.
- **Formatters**: registry các hàm định dạng, mặc định có bộ `vi-VN`; người dùng đăng ký thêm.

Yêu cầu: không có tác dụng phụ, không đọc file/mạng (ảnh được truyền vào dưới dạng bytes hoặc qua callback do host cung cấp). Biên dịch được sang `wasm32`.

### 2. Bindings
| Binding | Công cụ | Ghi chú |
|---|---|---|
| Node | napi-rs | Gói npm có prebuilt binary |
| Python | PyO3 + maturin | Wheel cho các nền tảng chính |
| WASM | wasm-bindgen | Browser (preview phía client), và Java qua runtime WASM thuần Java (vd. Chicory) |
| CLI | clap | Dùng cho test và script |

Binding chỉ ra được file Office. Muốn PDF → gọi server hoặc tự chạy converter.

### 3. bloomcast-convert
Trait `Converter` + các backend (chi tiết ở `06-converters.md`). Bộ chọn (router) dựa vào báo cáo của linter: template nằm trong safe subset → Typst; ngược lại → LibreOffice.

### 4. bloomcast-server (Rust + axum)
- REST API (xem `07-api.md`): render, lint, schema, quản lý template có version.
- Batch job trong bộ nhớ (một instance), webhook khi xong tới host được phép (ADR-0007); hàng đợi dùng chung có thể thêm sau.
- Lưu trữ template: filesystem/S3 (trait `TemplateStore`).
- Cache IR, cache kết quả theo hash(template_version, data, output).
- Gọi Gotenberg qua HTTP cho backend LibreOffice.

## Luồng một request

```mermaid
sequenceDiagram
  participant C as Client
  participant Core
  participant Conv as Converter
  C->>Core: compile(template) (1 lần, cache)
  Core-->>C: IR + lint report + schema
  C->>Core: render(IR, data)
  Core->>Core: validate(data, schema)
  Core-->>C: DOCX
  opt output = PDF
    C->>Conv: convert(DOCX, hint từ lint report)
    Conv-->>C: PDF
  end
```

## Cấu trúc repo

```
bloomcast/
├─ Cargo.toml                 (workspace)
├─ crates/
│  ├─ core/                   parser, ir, renderer, linter, schema, formatters
│  ├─ ooxml/                  đọc/ghi OOXML mức thấp (zip, quick-xml, relationships)
│  ├─ convert/                trait Converter + typst (tự viết, ADR-0006), libreoffice, graph
│  ├─ server/                 axum API, queue, storage
│  └─ cli/
├─ bindings/
│  ├─ node/  python/  wasm/
├─ fixtures/                  template + data + kết quả chuẩn (golden)
├─ docs/
└─ docker/                    compose: server + gotenberg
```

## Công nghệ
| Việc | Crate/công cụ (dự kiến) |
|---|---|
| Zip | `zip` |
| XML streaming | `quick-xml` |
| JSON / schema | `serde_json`, `schemars` hoặc tự sinh JSON Schema; validate bằng `jsonschema` |
| Parser cú pháp tag | `winnow` hoặc `chumsky` (hoặc viết tay) |
| Server | `axum`, `tokio`, `tower` |
| PDF fast path | Tự viết DOCX → DocModel → Typst trên crate `ooxml` của bloomcast, gọi `typst` + `typst-pdf` trực tiếp (ADR-0006). Tham khảo code office2pdf |
| PDF dự phòng | Gotenberg 8 (`gotenberg/gotenberg`) qua HTTP (`reqwest`) |
| Test ảnh | render PDF → PNG (`pdfium`/`mupdf`), so sánh bằng ngưỡng sai khác |

## Giới hạn an toàn (template là đầu vào không tin cậy)
Giá trị mặc định đề xuất, cấu hình được; vượt ngưỡng → lỗi rõ ràng, không panic.

| Giới hạn | Mặc định | Lý do |
|---|---|---|
| Kích thước file template | 20 MB | Chặn upload quá lớn |
| Tổng dung lượng giải nén | 200 MB, tỉ lệ nén tối đa 100:1 | Zip bomb |
| Số entry trong zip | 2.000 | Zip bomb dạng nhiều file |
| Đường dẫn entry | Từ chối `..`, đường dẫn tuyệt đối | Zip slip |
| XML | Không xử lý DTD/entity ngoài (quick-xml không resolve entity ngoài; từ chối `<!DOCTYPE`) | XXE, billion laughs |
| Độ sâu lồng khối tag | 32 | Stack overflow trong parser |
| Số lần lặp tổng khi render | 1.000.000 node | Dữ liệu lớn bất thường |
| Thời gian render | Timeout ở server (không ở core) | DoS |

## Nguyên tắc hiệu năng
1. Compile một lần, render nhiều lần (cache IR).
2. XML streaming, không giữ DOM toàn bộ.
3. Bước PDF là nút cổ chai → ưu tiên fast path, pool LibreOffice, scale ngang, hàng đợi.
4. Cache kết quả theo hash đầu vào.
