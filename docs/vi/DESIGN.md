# Thiết kế

> Bản dịch tiếng Việt. Bản gốc là tiếng Anh: [`../en/DESIGN.md`](../en/DESIGN.md); hai bản lệch nhau thì bản tiếng Anh đúng.

Bloomcast được xây thế nào: các tầng, pipeline compile và render, các bẫy OOXML đã xử lý và giới hạn an toàn. Cú pháp template xem [hướng dẫn template](guide/templates.md); backend PDF xem [Xuất PDF](guide/pdf.md).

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
| WASM | wasm-bindgen | Browser (preview phía client) và Node không cần mã native |
| Java | JNI (ADR 0008) | Cùng API với các binding khác |
| CLI | clap | Dùng cho test và script |

Binding chỉ ra được file Office. Muốn PDF → gọi server hoặc tự chạy converter.

### 3. bloomcast-convert
Trait `Converter` + các backend (chi tiết ở `guide/pdf.md`). Bộ chọn (router) dùng backend được nêu trong `engine=`; `auto` thử lần lượt các backend trong `BLOOMCAST_AUTO_ORDER` (mặc định Typst rồi LibreOffice) và chuyển sang backend sau khi backend trước thất bại: ngoài phạm vi hỗ trợ (`ConvertError::Unsupported`, trường hợp thường gặp), hết thời gian hoặc lỗi. Mỗi lần chuyển được ghi log và đếm trong `GET /v1/stats`.

### 4. bloomcast-server (Rust + axum)
- REST API (xem `guide/api.md`): render, lint, schema, quản lý template có version.
- Batch job trong bộ nhớ (một instance), webhook khi xong tới host được phép (ADR 0006); hàng đợi dùng chung có thể thêm sau.
- Lưu trữ template: một thư mục (`BLOOMCAST_TEMPLATE_DIR`); kho kiểu S3 là ý tưởng để sau.
- Cache template đã compile trong bộ nhớ; không cache kết quả render.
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
├─ crates/
│  ├─ ooxml/      đọc/ghi package, giới hạn an toàn (zip, quick-xml)
│  ├─ core/       normalize, syntax, ir, render, schema, format, image, richtext, sheet, slide
│  ├─ convert/    trait Converter, router, backend Gotenberg
│  ├─ typst/      đường nhanh DOCX → DocModel → Typst → PDF (ADR 0004)
│  ├─ fidelity/   raster PDF và chấm điểm hình ảnh (công cụ dev)
│  ├─ server/     API axum, kho template, batch job
│  └─ cli/        render, lint, schema
├─ bindings/      node/ (napi-rs) · python/ (PyO3) · wasm/ (wasm-bindgen)
├─ fixtures/      template + dữ liệu + kết quả chuẩn cho mỗi case
├─ docs/          en/ · vi/ · adr/ · ROADMAP.md · assets/
└─ docker/        image server, Gotenberg kèm font, fuzz và build WASM
```

## Công nghệ
| Việc | Crate/công cụ |
|---|---|
| Zip | `zip` |
| XML streaming | `quick-xml` |
| JSON / schema | `serde_json`; JSON Schema (draft 2020-12) do code của mình sinh ra |
| Parser cú pháp tag | Viết tay (ngữ pháp nhỏ, vị trí lỗi chính xác) |
| Số thập phân chính xác | Tự cài bằng `i128` có thang (`format/decimal.rs`) |
| Server | `axum`, `tokio`, `tower` |
| PDF fast path | Tự viết DOCX → DocModel → Typst trên crate `ooxml` của Bloomcast, gọi `typst` + `typst-pdf` trực tiếp (ADR 0004); EMF/WMF qua `metafile` |
| PDF dự phòng | Gotenberg 9 (`gotenberg/gotenberg`; bản 8 vẫn chạy) qua HTTP (`reqwest`) |
| Test hình ảnh | PDF → pixel ngay trong tiến trình bằng `hayro`, SSIM mật độ mực (`bloomcast-fidelity`) |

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
| Kích thước biểu thức | 256 toán tử, 32 cặp ngoặc lồng nhau mỗi thẻ (E001) | Tràn stack khi duyệt biểu thức sâu |
| Số phần tử lặp khi render | 1.000.000 mỗi part, vòng lồng nhau tính mỗi lần (E007) | Vòng lặp nhân khối lượng công việc |
| Thời gian render | Timeout ở server (không ở core) | DoS |

## Nguyên tắc hiệu năng
1. Compile một lần, render nhiều lần (cache IR).
2. XML streaming, không giữ DOM toàn bộ.
3. Bước PDF là nút cổ chai → ưu tiên fast path, pool LibreOffice, scale ngang, hàng đợi.
4. Cache template đã compile theo `sha256(template)` + phiên bản engine + tùy chọn; không cache kết quả render.

## Cấu trúc DOCX cần xử lý
DOCX là file zip chứa các part XML:
- `word/document.xml` — thân tài liệu
- `word/header*.xml`, `word/footer*.xml` — header/footer (phải render tag ở đây)
- `word/footnotes.xml`, `word/endnotes.xml` (v1)
- `word/_rels/*.rels` — quan hệ (ảnh, header…)
- `word/media/*` — ảnh
- `[Content_Types].xml` — khai báo loại nội dung (phải cập nhật khi thêm ảnh định dạng mới)
- `word/styles.xml`, `word/numbering.xml` — đọc, hạn chế sửa

## Pipeline compile

1. **Unzip** → danh sách part.
2. **Chuẩn hóa run** (vấn đề khó nhất): Word thường tách `{{ten_khach}}` thành nhiều `<w:r>` do kiểm tra chính tả, lịch sử chỉnh sửa (`w:rsidR`), bookmark, `proofErr`. Thuật toán:
   - Duyệt từng đoạn `<w:p>`, nối text của các `<w:t>` thành chuỗi phẳng kèm bảng ánh xạ offset → (run, vị trí).
   - Tìm tag trên chuỗi phẳng.
   - Với mỗi tag vắt qua nhiều run: gom toàn bộ text tag vào **run đầu tiên** (giữ `<w:rPr>` của run đầu), xóa phần tag ở các run sau, giữ lại text không thuộc tag. Nếu các run khác `rPr` thì phát **W103** kèm vị trí: trên template thật, không quy tắc tự động nào chọn đúng định dạng mọi lúc (`notes/template-survey.md` §2.2).
   - Xóa `<w:proofErr>` nằm giữa tag. Giữ nguyên `<w:bookmarkStart/End>` (chúng sẽ nằm cạnh run đã gộp): xóa chỉ một đầu của cặp bookmark sẽ làm hỏng tài liệu.
   - Run không còn chữ và không còn nội dung nào khác sau khi gộp thì bị xóa; `<w:t>` có khoảng trắng ở đầu/cuối thì được thêm `xml:space="preserve"`.
   - Không đụng tới run có `<w:fldChar>`/`<w:instrText>` (field) trừ khi tag nằm hoàn toàn trong text hiển thị.
3. **Tokenize + parse** tag thành AST theo `guide/templates.md`.
4. **Xác định scope** của khối (inline/đoạn/hàng/bảng/section) dựa vào vị trí node XML tổ tiên chung của tag mở và đóng. Content control (`w:sdt`/`w:sdtContent`) trong suốt với việc tìm tổ tiên: đi xuyên qua, không coi là ranh giới. Tổ tiên chung là `p` → inline; `tc`/`tr` → hàng đó; `tbl` → các hàng từ hàng có tag mở đến hàng có tag đóng; còn lại → các đoạn (hoặc content control, bảng) anh em từ cái chứa tag mở đến cái chứa tag đóng. Đơn vị chỉ chứa tag điều khiển bị bỏ, khối bắt đầu sau nó/kết thúc trước nó (`guide/templates.md` §3).
5. **Dựng IR**: chuỗi các *segment* XML tĩnh xen kẽ *node động* (biến, khối lặp, khối điều kiện, ảnh). Segment tĩnh lưu dưới dạng bytes để render chỉ là nối chuỗi. Mọi `<w:t>` chứa tag được thêm `xml:space="preserve"` lúc compile. IR serialize được (`CompiledTemplate`, serde) để cache.
6. **Lint + sinh schema** trên IR.
7. **Cache** IR theo `sha256(template bytes) + phiên bản engine + cấu hình`.

## Pipeline render
1. Validate dữ liệu theo schema (lenient/strict).
2. Duyệt IR, ghi ra `Vec<u8>`/writer streaming cho từng part:
   - Biến: escape XML (`& < > " '`), `\n` → `</w:t><w:br/><w:t xml:space="preserve">`, luôn đặt `xml:space="preserve"` khi có khoảng trắng đầu/cuối.
   - Lặp: render nội dung khối N lần với context con.
   - Điều kiện: chọn nhánh.
   - Đoạn/hàng chỉ còn tag điều khiển → bỏ.
3. **Rich text** (`{{~…}}`): lúc compile chọn chế độ theo chỗ đặt tag (`ir/rich.rs`) và giữ nội dung `w:rPr` của run chứa tag, cùng nội dung `w:pPr` của đoạn khi tag đứng một mình trong một đoạn đơn giản (không có nội dung hiện ra nào khác, bookmark, field hay ngắt section); khi đó node phủ cả `<w:p>`. Lúc render đọc HTML thành đoạn/danh sách/bảng (`richtext/html.rs`), rồi ghi hoặc các run giữa một `<w:t>`/`<w:r>` được đóng và mở lại, hoặc các đoạn và bảng mới. Thuộc tính run và đoạn thêm vào được ghép với của template theo thứ tự schema (`richtext/props.rs`). Link thành `w:hyperlink` với một relationship external cho mỗi URL (`rIdBloomcastLinkN`).
4. **Ảnh**: thêm file vào `word/media/` (mỗi ảnh khác nhau một part, `bloomcast-imageN.ext`), khai báo `Default` content type cho phần mở rộng, và relationship từ mỗi part hiển thị ảnh (`rIdBloomcastImageN`, chưa dùng trong part đó); tạo `<w:drawing>` với kích thước EMU (1 cm = 360000 EMU), namespace khai báo ngay trên drawing, id của `wp:docPr` bắt đầu từ 100001 để header và thân văn bản không trùng. Tag trong văn bản: đóng `<w:t>`, ghi drawing trong cùng run rồi mở lại `<w:t>`. Ảnh mẫu (tag trong alt text) được compile thành node ảnh chứa `<w:drawing>` của nó cùng vị trí byte của `r:embed` và mọi `cx`/`cy`; lúc render thay id relationship và, chỉ khi có ghi kích thước, thay extent.
5. **ID duy nhất**: khi nhân bản nội dung có `w14:paraId`, `wp:docPr id`, bookmark… phải sinh lại ID để tránh Word báo file lỗi. Làm bằng một lượt quét trên từng part đã render: lần xuất hiện đầu giữ nguyên giá trị; các lần sau được cấp `w14:paraId`/`w14:textId` mới (8 chữ số hex, nhỏ hơn `80000000`), `wp:docPr id` và `w:id` của bookmark (max + 1, mỗi `bookmarkEnd` đi theo start gần nhất có cùng ID cũ) và tên bookmark (`name_2`, `name_3`…).
   Sau đó **sửa cấu trúc**: bảng không còn hàng nào thì bị xóa; `w:tc` hoặc `w:txbxContent` không còn đoạn văn, hoặc kết thúc bằng một bảng, được thêm `<w:p/>` rỗng.
6. Zip lại (giữ thứ tự `[Content_Types].xml` đầu tiên, nén deflate).

## Những bẫy đã biết
| Bẫy | Cách xử lý |
|---|---|
| Tag bị tách run | Chuẩn hóa run (bước 2) |
| Smart quotes `“ ”` trong biểu thức | Parser chấp nhận cả `"` và `“ ”` |
| Autocorrect đổi `--`, `...` | Không dùng các ký tự này trong cú pháp |
| ID trùng sau khi nhân bản | Sinh lại ID |
| Ô bảng rỗng sau khi xóa nội dung | Mỗi `<w:tc>` phải còn ít nhất một `<w:p>` |
| Danh sách đánh số khi lặp đoạn | Giữ `w:numPr`; tùy chọn restart numbering (v1) |
| Header/footer có tag | Render như document.xml, context = root |
| Track changes còn trong template | W105 lúc compile (mỗi part một cảnh báo, kèm số lượng); tùy chọn accept-all trước khi compile: chưa có |
| `{` lẻ trong văn bản thường | Chỉ coi là tag khi gặp `{{`; không bao giờ gom vượt quá đoạn hiện tại |
| Chữ đã xóa (`w:delText`) hoặc mã field (`w:instrText`) có `{{` | Chỉ tìm tag trong `<w:t>`; bỏ qua `delText`/`instrText` |
| Phần tử khác (`w:tab`, `w:br`, `w:drawing`, `fldChar`) nằm giữa một tag | Lỗi có vị trí, không xóa im lặng |
| Output không tất định (ID ngẫu nhiên, thứ tự zip ngẫu nhiên) | ID tăng dần từ max hiện có; giữ thứ tự entry gốc; cố định timestamp entry zip |
| Ảnh không phải PNG nhưng khai báo PNG | Nhận diện định dạng theo magic bytes |

## XLSX / PPTX (v1)
- XLSX (đã xong, `crates/core/src/sheet/`, cú pháp ở `guide/templates.md` §11): text của ô được đọc từ shared hoặc inline string; ô có tag được ghi thành inline string (hoặc số/boolean có kiểu khi tag đứng một mình), và shared string không còn dùng được làm rỗng. Compile tách XML của sheet tại `<sheetData>` và biến các hàng thành `RowItem` (hàng, khoảng trống, khối theo hàng); shared formula được tách trước. Render đánh số hàng khi đi qua và ghi lại, cho mỗi hàng của template, từng bản sao đã đi đâu (`RowMap`, bản sao được nhận diện bằng khối và chỉ số bản sao); công thức được ghi thành dấu và hoàn tất khi mọi hàng đã có số, để một tham chiếu trỏ về cùng bản sao, về mọi bản sao (vùng) hoặc về bản sao đầu. XML sau `</sheetData>` (ô gộp, định dạng có điều kiện, validation, link, ngắt trang) cùng defined name và table của workbook được dời qua cùng bản đồ đó; `calcChain.xml` bị bỏ và đặt `fullCalcOnLoad`, vì giá trị cache bị bỏ.
- PPTX (đã xong, `crates/core/src/slide.rs`, cú pháp ở `guide/templates.md` §12): slide và trang ghi chú đi qua pipeline của Word, vì text DrawingML (`a:p`/`a:r`/`a:t`) cùng hình dạng: `normalize::drawingml(part)` tắt những gì chỉ Word có (`xml:space` trên `a:t`, schema cấm; sửa bảng và ô, vì `a:tc` chứa `a:txBody` chứ không chứa đoạn; text body rỗng được thêm `<a:p/>`), thuộc tính run so sánh cả thuộc tính của `a:rPr` lẫn phần tử con, và ảnh alt text là `p:pic` với `p:cNvPr`. Block `scope="slide"` được tìm sau khi chuẩn hóa; hai tag bị cắt bỏ (cùng đoạn hoặc hình chứa chúng khi không còn gì khác), slide được chuẩn hóa lại và IR được bọc trong node `Each`/`If` với `Scope::Slide`. Khi render mỗi bản sao cho một XML; sau khi thêm media, bản đầu thay slide, các bản khác thành part `slideN.xml` mới với quan hệ của slide (trừ ghi chú), content type `Override`, quan hệ từ presentation và `p:sldId` ngay sau của bản gốc; không có bản nào thì xóa slide, ghi chú và `p:sldId` của nó.

## API nội bộ (Rust)
```rust
let engine = Engine::new(
    Options::default()
        .with_formatter("upper", |v, _args| /* … */)
        .with_image_resolver(|reference: &str| -> Result<Vec<u8>, String> { /* … */ })
        .with_partials(|name: &str| -> Option<Vec<u8>> { /* … */ }),
);
let compiled: CompiledTemplate = engine.compile(&template_bytes)?; // Result<_, CoreError>
compiled.diagnostics;                // lint: lỗi (E…) và cảnh báo (W…)
compiled.schema();                   // JSON Schema của dữ liệu template đọc
engine.validate(&compiled, &data);   // kiểm tra dữ liệu mà không render
let out: Rendered = engine.render(&compiled, &data)?;
out.document;                        // DOCX, XLSX hoặc PPTX, cùng loại với template
out.diagnostics;                     // W101/W102 gặp khi render
```
`CompiledTemplate` là `Serialize`/`Deserialize`, nên host có thể cache nó.
