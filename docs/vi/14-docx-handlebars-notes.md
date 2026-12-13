# 14 — Ghi chú đọc code docx-handlebars

> English (bản gốc): [../14-docx-handlebars-notes.md](../14-docx-handlebars-notes.md)

> Đọc ngày 12/12/2026, bản **0.3.3** (mã nguồn từ gói crates.io, MIT). Mục đích: học cách ghép tag bị Word tách run và cách render, chuẩn bị cho S2–S7 trong `12-development-plan.md`. Chỉ đọc, không build/chạy.
> Nguồn: <https://github.com/sail-sail/docx-handlebars>. Toàn bộ crate chỉ ~1.500 dòng: `utils.rs` (ghép run, xóa hàng), `template.rs` (pipeline, helper ảnh), `imagesize.rs`, `ole.rs`.

## 1. Pipeline
```
bytes → kiểm tra chữ ký zip → giải nén TẤT CẢ entry vào HashMap<String, Vec<u8>>
      → với header*.xml, document.xml, footer*.xml:
          merge_handlebars_in_xml (ghép run)
          → handlebars.render_template(XML thô, data)     ← render thẳng trên chuỗi XML
          → fix_drawing_with_placeholders + xóa hàng có marker
      → nén lại (duyệt HashMap)
```
- Dùng crate `handlebars` nguyên bản, `strict_mode = false` (thiếu biến → chuỗi rỗng). Helper: `eq ne gt lt upper lower len img removeTableRow`.
- Escape giá trị: dùng escape HTML mặc định của handlebars (`& < > " ' \` =` thành entity) — hợp lệ trong XML nhưng `\n` **không** thành `<w:br/>`.

## 2. Thuật toán ghép run (`utils.rs::merge_handlebars_in_xml`)
- Đọc toàn bộ XML bằng quick-xml, **đếm dấu `{`/`}` trên mọi text node**. Khi số `{` > 0: bỏ qua (xóa) **mọi** thẻ XML gặp phải và cộng dồn text; khi cân bằng lại thì xả text ra.
- Kết quả trên ví dụ đơn giản đúng như thiết kế của bloomcast: text của tag dồn vào run đầu (giữ `<w:rPr>` của run đầu), thẻ đóng của run cuối được giữ.

```
<w:r><w:rPr>B</w:rPr><w:t>{</w:t></w:r><w:r><w:t>{ten}}</w:t></w:r>
→ <w:r><w:rPr>B</w:rPr><w:t>{{ten}}</w:t></w:r>
```

### Lỗi/giới hạn tìm thấy (bloomcast phải tránh)
| # | Vấn đề | Hậu quả | bloomcast làm |
|---|---|---|---|
| 1 | Bắt đầu gom từ **một** dấu `{` (không cần `{{`) và không bao giờ dừng nếu thiếu `}` | Văn bản thường có `{` lẻ (ví dụ JSON, công thức) → **nuốt toàn bộ thẻ XML phía sau** → file hỏng | Chỉ kích hoạt khi gặp `{{`; tag chưa đóng trong đoạn → lỗi E001 có vị trí |
| 2 | Không giới hạn trong một đoạn `<w:p>` | Tag "vắt" qua nhiều đoạn/ô bảng bị nối làm một, xóa ranh giới đoạn | Chuẩn hóa **theo từng `<w:p>`**, không bao giờ vượt đoạn |
| 3 | Đếm text của **mọi** node, kể cả `w:delText` (chữ đã xóa trong track changes), `w:instrText` (mã field), text trong drawing | Chữ đã xóa có `{{` được ghép vào chữ thật; field bị phá | Chỉ đọc `<w:t>`; bỏ qua `w:delText`; không đụng field (`fldChar`/`instrText`) |
| 4 | Xóa **mọi** thẻ nằm giữa tag | `<w:tab/>`, `<w:br/>`, `<w:drawing>`, `fldChar` lọt vào giữa tag bị **xóa im lặng** | Chỉ được bỏ `proofErr`, `bookmarkStart/End`, `rPr` của run sau; gặp phần tử khác giữa tag → lỗi có vị trí |
| 5 | Không xử lý smart quote `“ ”` (Word tự đổi `"`) | `{{#if (eq loai "VIP")}}` không khớp | Parser chấp nhận `“ ”` (đã có trong `05` §bẫy) |
| 6 | Làm trên `String` toàn bộ file, nhiều lần copy | Tốn bộ nhớ với file lớn | Streaming theo đoạn |

## 3. Render trên XML thô — vấn đề phạm vi lặp
- `{{#each}}…{{/each}}` nhân bản **đúng đoạn chuỗi XML** nằm giữa hai tag. Đặt hai tag trong cùng `<w:t>` thì đúng (lặp inline); đặt ở hai ô/đoạn khác nhau thì phần XML bị nhân bản là một lát cắt không cân bằng (`</w:t></w:r></w:p></w:tc>…<w:tc><w:p><w:r><w:t>`).
- Cách chữa của họ: helper `{{removeTableRow}}` in ra một UUID cố định; sau render, xóa mọi `<w:tr>` chứa UUID đó. Người soạn phải đặt `{{#each}}` và `{{/each}}` ở **hàng phụ** có `{{removeTableRow}}` để các hàng "rác" bị xóa. Mẹo thông minh nhưng khó dạy cho người nghiệp vụ, và **không có kiểm tra** nên XML không cân bằng sẽ ra file hỏng mà không báo lỗi.
- **Xác nhận khác biệt của bloomcast**: scope được xác định **theo cấu trúc** (đoạn/hàng/bảng, `04-template-syntax.md` §3) và IR (S4), không render chuỗi XML thô; lặp hàng bảng chỉ cần `{{#each}}` ở ô đầu và `{{/each}}` ở ô cuối của **chính hàng đó**.

## 4. Ảnh (`img` helper)
- Đóng `</w:t></w:r>`, chèn `<w:r><w:drawing>…</w:drawing></w:r>`, mở lại `<w:r><w:t>` → sau đó sửa các chuỗi `<w:t><w:drawing>` bằng `replace`. Run mở lại **mất `<w:rPr>`** của run gốc.
- Luôn ghi ảnh thành `media/{rid}.png` và khai báo content type `png` — kể cả khi dữ liệu là JPEG/GIF. Kích thước đọc từ header ảnh (`imagesize.rs`), 1 px = 9525 EMU.
- `rId`, `docPr id` (9 chữ số), `wp14:anchorId` sinh **ngẫu nhiên bằng UUID** → output không tất định; `docPr id` có thể trùng (xác suất thấp).
- Chỉ đăng ký helper ảnh cho `document.xml` (header/footer có file `.rels` riêng nên không làm).
- bloomcast làm: nhận diện định dạng ảnh theo magic bytes, content type đúng; ID tăng dần tất định (max id hiện có + 1); ảnh trong header/footer dùng `.rels` của chính part đó; giữ `rPr`.

## 5. Gói zip & an toàn
- Giải nén toàn bộ entry vào bộ nhớ, **không giới hạn kích thước/tỉ lệ nén/số entry** → dễ bị zip bomb.
- Kiểm tra chữ ký zip ở 4 byte đầu; `ole.rs` để nhận diện file OLE (mã hóa / .doc).
- Ghi lại zip bằng cách **duyệt HashMap** → thứ tự entry ngẫu nhiên, `[Content_Types].xml` không chắc đứng đầu, output không tất định.
- Nén lại mọi part (không giữ nguyên byte của part không đụng tới).
- bloomcast làm: giới hạn ở `03-architecture.md` §Giới hạn an toàn; thứ tự entry giữ như file gốc, `[Content_Types].xml` đầu; part không đổi giữ nguyên byte.

## 6. Lỗi
- Lỗi là chuỗi thông điệp của crate handlebars (+ tên file part), **không có vị trí** đoạn/bảng/ô, không có mã lỗi; thông điệp tiếng Trung.
- Không có linter, không sinh schema, không có formatter tiền/ngày/số→chữ.

## 7. Điều nên lấy
1. Ý tưởng cốt lõi của ghép run (dồn text tag vào run đầu, giữ `rPr` run đầu) — **khớp** thiết kế `05-rendering-engine.md`, nên giữ.
2. Đọc kích thước ảnh từ header để tự tính chiều còn lại theo tỉ lệ (`imagesize.rs`).
3. Phát hiện OLE2 để báo "file mã hóa / .doc cũ" rõ ràng (office2pdf cũng làm).

## 8. Bổ sung vào kế hoạch
- **S2 (chuẩn hóa run)** — thêm test cho: `{` lẻ trong văn bản thường; tag chứa `w:delText` (track changes); tag vắt qua `<w:tab/>`/`<w:br/>`; tag trong field; `{{` không đóng trong đoạn; tag nằm gọn trong một run (không được sửa XML).
- **S5/S7** — test **tất định**: render hai lần cùng đầu vào → output giống từng byte (ID, thứ tự zip, timestamp entry zip).
- **S7 (ảnh)** — nhận diện PNG/JPEG/GIF theo magic bytes; ảnh trong header/footer.
- **Định vị (G3)** — đọc code cho thấy docx-handlebars thiếu đúng các thứ bloomcast định làm khác: scope theo cấu trúc, lỗi có vị trí, linter/schema, formatter VN, an toàn đầu vào, output tất định. Kiến trúc "render trên XML thô" của họ cũng khó sửa thành scope theo cấu trúc → đóng góp vào đó gần như là viết lại. Cổng G3 vẫn cần chạy thử trên template VN thật để xác nhận.
