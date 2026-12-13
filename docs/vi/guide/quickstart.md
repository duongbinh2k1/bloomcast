# Bắt đầu nhanh

Bloomcast chưa phát hành lên crates.io, npm hay PyPI. Trước bản phát hành đầu tiên, hãy build từ mã nguồn với Rust 1.89 trở lên (server và backend PDF Typst cần 1.92).

```bash
git clone https://github.com/duongbinh2k1/bloomcast
cd bloomcast
cargo build --release -p bloomcast-cli    # → target/release/bloomcast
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

PDF do server tạo: dùng backend Typst chạy trong tiến trình khi tài liệu nằm trong subset của nó, còn lại dùng LibreOffice (Gotenberg).

```bash
docker compose -f docker/compose.yaml up -d --build   # hoặc: podman compose
curl -s localhost:8080/v1/render \
  -F template=@invoice.docx -F data="$(cat data.json)" -F output=pdf -o out.pdf
```

Header `X-Bloomcast-Engine` cho biết backend nào đã vẽ PDF. Xem safe subset ở [Xuất PDF](pdf.md).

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
