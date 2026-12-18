# Bắt đầu nhanh

Bloomcast gồm các phần cài riêng được: CLI, server (chạy riêng hoặc bằng Docker) và engine dạng thư viện. Bản phát hành hiện tại là bản thử nghiệm `0.1.0-alpha.6`.

## 0. Cài đặt

**Binary CLI và server** (Linux, macOS; amd64, arm64):

```bash
curl -fsSL https://raw.githubusercontent.com/duongbinh2k1/bloomcast/main/install.sh | sh
```

Script cài `bloomcast` và `bloomcast-server` vào `~/.local/bin` sau khi đối chiếu file nén với `SHA256SUMS` của bản phát hành. `BLOOMCAST_VERSION=v0.1.0` để chọn bản, `BLOOMCAST_INSTALL=/usr/local/bin` để chọn thư mục khác. Trên Windows, tải `bloomcast_<phiên bản>_windows_amd64.zip` ở trang release (chỉ có CLI).

**Server bằng Docker** (có sẵn font; PDF do backend Typst chạy trong tiến trình tạo):

```bash
docker compose -f docker/compose.yaml up -d           # image đã phát hành trên ghcr.io
docker compose -f docker/compose.yaml up -d --build   # hoặc build từ mã nguồn
docker compose -f docker/compose.yaml -f docker/compose.libreoffice.yaml up -d   # kèm LibreOffice
```

Thêm `compose.libreoffice.yaml` (Gotenberg) khi cần PDF của template XLSX/PPTX và của văn bản nằm ngoài subset của Typst.

**Engine dạng thư viện**: `pip install --pre bloomcast` (Python; cần `--pre` khi mới chỉ có bản thử nghiệm), `npm install @bloomcast/node@next` (Node 22 trở lên; cần `@next` khi mới chỉ có bản thử nghiệm), file jar Java trong [trang phát hành](https://github.com/duongbinh2k1/bloomcast/releases) (Java 8 trở lên; chưa có trên Maven Central), hoặc trong Rust `cargo add bloomcast-core@0.1.0-alpha.6` (cần ghi phiên bản khi mới chỉ có bản thử nghiệm). Cách dùng từng ngôn ngữ có trong [hướng dẫn API](api#sdk-in-process); trên trình duyệt, thử [trang dùng thử](../demo).

**CLI bằng cargo**: `cargo install bloomcast-cli --version 0.1.0-alpha.6` (Rust 1.89 trở lên), và `cargo install bloomcast-server --version 0.1.0-alpha.6` (1.92) cho server.

**Từ mã nguồn** (Rust 1.89+ cho engine và CLI, 1.92 cho server và backend PDF Typst):

```bash
git clone https://github.com/duongbinh2k1/bloomcast
cd bloomcast
cargo build --release -p bloomcast-cli -p bloomcast-server   # → target/release/
```

## 1. Viết template

Mở Word và gõ tag vào chỗ cần điền dữ liệu. Định dạng tag như muốn kết quả hiện ra: `{{customer.name}}` in đậm thì tên in ra cũng đậm.

```
Hóa đơn {{invoice_no}}                     Ngày: {{issued | date:"DD/MM/YYYY"}}
Khách hàng: {{customer.name}}

| STT             | Hàng hóa      | SL           | Thành tiền                  |
| {{#each items}}{{@number}} | {{name}} | {{qty}} | {{qty * price | money}}{{/each}} |

Tổng cộng: {{sum items "amount" | money}} ({{sum items "amount" | words:"vi":"đồng"}})
{{#if note}}Ghi chú: {{note}}{{/if}}
```

`{{#each}}` ở ô đầu và `{{/each}}` ở ô cuối của cùng một dòng bảng sẽ lặp dòng đó cho mỗi phần tử. [Hướng dẫn template](templates.md) liệt kê mọi loại tag.

## 2. Kiểm tra

Repo có sẵn template mẫu trong `fixtures/`; `fixtures/invoice-basic/` chứa `template.docx` và `data.json` của nó. Các lệnh dưới đây dùng `invoice.docx` của bạn, hoặc dùng file mẫu đó:

```bash
bloomcast lint fixtures/invoice-basic/template.docx
bloomcast render -t fixtures/invoice-basic/template.docx -d fixtures/invoice-basic/data.json -o out.docx
```

Với template của bạn:

```bash
bloomcast lint invoice.docx                  # lỗi cú pháp kèm vị trí
bloomcast schema invoice.docx > schema.json  # JSON mà template cần
```

## 3. Render

```bash
bloomcast render -t invoice.docx -d data.json -o out.docx
bloomcast lint invoice.docx --data data.json   # kiểm tra dữ liệu mà không render
```

Trường thiếu thì in rỗng và báo cảnh báo; `--strict` biến chúng thành lỗi.

## 4. Lấy PDF

PDF do server tạo: dùng backend Typst chạy trong tiến trình khi tài liệu nằm trong subset của nó, còn lại dùng LibreOffice (Gotenberg) nếu server được chạy kèm `docker/compose.libreoffice.yaml`.

```bash
docker compose -f docker/compose.yaml up -d --build   # hoặc: podman compose
curl -s localhost:8080/v1/render \
  -F template=@invoice.docx -F data="$(cat data.json)" -F output=pdf -o out.pdf
```

Header `X-Bloomcast-Engine` cho biết backend nào đã vẽ PDF; `GET /v1/stats` đếm số PDF theo backend và lý do Typst phải chuyển văn bản đi. Xem safe subset ở [Xuất PDF](pdf.md).

## 5. Từ code

Node (`bindings/node`), Python (`bindings/python`) và WASM (`bindings/wasm`) bọc cùng một engine với cùng API:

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

Compile một lần, render nhiều lần: template đã compile dùng chung giữa các luồng an toàn. Cách build từng binding có trong [hướng dẫn API](api.md).
