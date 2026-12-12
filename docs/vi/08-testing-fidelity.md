# 08 — Kiểm thử & độ trung thực

> English (bản gốc): [../08-testing-fidelity.md](../08-testing-fidelity.md)

Mục tiêu: **file sau khi điền trông như người soạn gõ tay vào template; PDF trông như khi mở bằng Word.**

## Bộ fixture
```
fixtures/<tên-case>/
├─ template.docx
├─ data.json
├─ expected.docx         (golden, sinh lần đầu rồi review tay)
├─ reference-word.pdf    (in từ Microsoft Word — chuẩn so sánh PDF)
└─ meta.toml             (mô tả, tính năng dùng, ngưỡng sai khác)
```
Cách bố trí và công cụ hiện tại:
- Fixture viết từ đầu với dữ liệu bịa. `src/document.xml` (cùng `src/header1.xml`, `src/footer1.xml`, `src/comments.xml` nếu có) là nguồn dễ đọc; `cargo run -p docgen-core --example build_fixture -- fixtures/<case>` đóng gói thành `template.docx`.
- `meta.toml` còn đặt tùy chọn engine: `strict = true|false`, `strip_comments = true|false`.
- `cargo test -p docgen-core --test fixtures` render mọi case, kiểm tra output ổn định (render hai lần ra cùng bytes), XML hợp lệ, không còn tag, và so **từng part theo từng byte** với `expected.docx`. `UPDATE_GOLDEN=1` ghi lại golden: duyệt diff trước khi commit. Khi golden đến từ Word sẽ cần so sánh đã chuẩn hóa (bỏ rsid, sắp xếp thuộc tính).
- Chưa có `reference-word.pdf` (CI không có Word); sẽ có cùng lớp kiểm tra hình ảnh.
Nhóm case: biến, run bị tách, lặp inline/đoạn/hàng/bảng, lặp lồng, if/else, formatter VN, ảnh, header/footer, bảng gộp ô, danh sách đánh số, tiếng Việt có dấu, file lớn (1000+ hàng).

## Các tầng test
| Tầng | Kiểm tra |
|---|---|
| Unit | Parser, biểu thức, formatter (số→chữ tiếng Việt có bảng test riêng) |
| XML golden | So `document.xml` đã chuẩn hóa (bỏ rsid, sắp xếp attribute) với golden |
| Hợp lệ | Mở lại bằng parser OOXML; validate theo schema OOXML; (CI tùy chọn) mở bằng LibreOffice headless không lỗi |
| Ảnh (visual) | PDF → PNG từng trang → so với `reference-word.pdf` bằng tỉ lệ pixel khác + SSIM; ngưỡng theo case |
| Fuzz | `cargo fuzz` cho parser tag và đọc zip/XML (đầu vào không tin cậy) |
| Property | Render với dữ liệu ngẫu nhiên theo schema → luôn ra file hợp lệ |
| Tất định | Render hai lần cùng đầu vào → output giống từng byte (ID, thứ tự entry zip, timestamp) |

## Báo cáo fidelity
CI xuất bảng: case × backend (typst / libreoffice) → điểm sai khác, ảnh diff. Công bố trên docs site để người dùng biết rõ tính năng nào render chuẩn đến đâu.

## Benchmark
| Chỉ số | Mục tiêu ban đầu (ước lượng, đo lại) |
|---|---|
| compile hợp đồng 5 trang | < 20 ms |
| render (IR đã cache) | < 5 ms |
| Typst → PDF | < 100 ms |
| LibreOffice → PDF | 0,5–3 s (tham chiếu) |
| Bộ nhớ render 1000 hàng | < 100 MB |
Dùng `criterion`; chạy trên CI để phát hiện hồi quy.
