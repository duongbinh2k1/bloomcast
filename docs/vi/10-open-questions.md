# 10 — Câu hỏi mở & rủi ro

> English (bản gốc): [../10-open-questions.md](../10-open-questions.md)

## Cần quyết
| # | Câu hỏi | Lựa chọn | Ghi chú |
|---|---|---|---|
| Q1 | Tên dự án | — | **`bloomcast`, `bloomcast-core`, `bloomcast-render` đã bị chiếm trên crates.io** (12/2026) → phải đổi tên trước khi publish. Kiểm tra cả npm, PyPI, GitHub |
| Q2 | Nhắm thị trường đầu tiên | VN trước / quốc tế ngay | Ảnh hưởng thứ tự formatter. Tài liệu đã song ngữ: tiếng Anh là bản gốc, tiếng Việt ở `docs/vi/` (2026-12-12) |
| Q3 | Delimiter mặc định | **Đã chốt**: `{{ }}` (2026-12-12) | Người dùng đồng ý giữ sau khi xem template mẫu. Vẫn cấu hình được. Giữ ADR-0003 |
| Q4 | Mô hình bền vững | Sponsor / dịch vụ hỗ trợ / bản cloud host | Không ảnh hưởng giấy phép lõi |
| Q5 | Java: WASM (Chicory/Endive) hay chỉ REST client | — | Chicory 1.0 → đổi tên Endive; AOT còn experimental. Đề xuất: v1 chỉ REST client, WASM để sau |
| Q6 | Parser cú pháp: thư viện hay viết tay | winnow / chumsky / tay | Ưu tiên thông báo lỗi tốt. Đề xuất: viết tay (ngữ pháp nhỏ, kiểm soát vị trí lỗi tốt nhất) |
| Q7 | Đường nhanh PDF: dùng office2pdf hay tự viết | **Đã chốt**: tự viết, tham khảo code office2pdf | ADR-0006 |
| Q8 | Dùng `docx-rs` hay tự viết lớp OOXML | docx-rs / quick-xml tự viết | Đề xuất: **tự viết trên quick-xml** cho core — cần giữ nguyên byte các phần không đụng tới để không mất định dạng; docx-rs dựng mô hình đầy đủ nên dễ làm rơi thuộc tính lạ |

## Cần kiểm chứng (spike)
- [x] Đã đo so với office2pdf (12/2026, `08-testing-fidelity.md`): backend Typst của bloomcast đạt điểm cao hơn trên template thật; gộp ô, lặp header bảng và NUMPAGES đã xong. Còn mở: safe subset mở rộng dần theo template thật. Mục gốc: chốt safe subset (đo office2pdf để tham chiếu): justify tiếng Việt, bảng gộp ô (rowspan hiện chỉ cảnh báo), lặp header bảng, NUMPAGES. Typst bản thân đã hỗ trợ `rowspan/colspan`, `table.header(repeat: true)` và `counter(page).final()`.
- [ ] Độ lệch giữa Typst và Word trên template thật có chấp nhận được không.
- [ ] Chuẩn hóa run xử lý được template Word thật (track changes, field, content control `w:sdt`).
- [ ] Content control (`w:sdt`) — có nên hỗ trợ làm cách đánh dấu tag thay thế không.
- [x] Giới hạn API chuyển PDF của Microsoft Graph — đã ghi ở `06-converters.md` §3 (không có quota chính thức; file mã hóa bị từ chối; có báo cáo timeout).
- [ ] Giấy phép font đóng gói (chỉ dùng font có giấy phép cho phép phân phối).

## Rủi ro
| Rủi ro | Mức | Giảm thiểu |
|---|---|---|
| OOXML phức tạp hơn dự kiến | Cao | Giới hạn subset, linter cảnh báo, fixture từ template thật |
| Typst lệch nhiều so với Word | Trung bình | LibreOffice làm dự phòng, router tự chọn |
| Rust làm chậm giai đoạn đầu, ít người đóng góp | Trung bình | Docs tốt, issue "good first issue", tách crate rõ |
| poi-tl/docxtpl đã đủ tốt với nhiều người | Trung bình | Khác biệt bằng đa ngôn ngữ + linter/schema + fast path |
| Thiếu nguồn lực duy trì | Cao | Phạm vi v0.1 nhỏ, mô hình sponsor/hỗ trợ |
| Template độc hại (zip bomb, XXE) | Cao | Giới hạn ở `03-architecture.md` §Giới hạn an toàn, fuzz |
| Backend Typst tự viết tốn công hơn dự kiến | Trung bình | Chỉ safe subset, mở rộng dần theo fixture; có office2pdf làm bản tham khảo và chuẩn so sánh; Gotenberg dự phòng |
| API Typst đổi giữa các bản | Trung bình | Chỉ module `convert::typst` gọi Typst; pin phiên bản; xem office2pdf đã nâng cấp thế nào trước khi nâng |
| docx-handlebars (MIT, Rust+WASM) phát triển nhanh và chiếm chỗ | Thấp–Trung bình | Khác biệt bằng linter/schema/scope/VN/server; cân nhắc liên hệ hợp tác |

## Nhật ký research
### 2026-12-12 — research bàn giấy
- Đã có engine template DOCX bằng Rust: **docx-handlebars** (MIT, WASM) và **docxide-template** (MIT, chỉ thay biến). Xem `02-competitors.md`.
- Đã có **office2pdf** (Apache-2.0): DOCX/XLSX/PPTX → PDF qua Typst, không LibreOffice → đề xuất ADR-0005, sau đó chốt tự viết và tham khảo code của họ (ADR-0006).
- Tên `bloomcast*` đã bị chiếm trên crates.io (Q1).
- Gotenberg 8.30.x, image 422–669 MiB. Chicory → Endive.
- Chưa xác minh: Typst có mẫu hyphenation tiếng Việt không — **không quan trọng** vì tiếng Việt là ngôn ngữ đơn âm tiết cách nhau bằng dấu cách, justify chỉ cần giãn khoảng trắng, không cần ngắt từ.

### 2026-12-12 — đọc code office2pdf 0.11.1
- Ghi chú đầy đủ ở `13-office2pdf-notes.md`. Ý chính: ~105k dòng không tính test; dùng docx-rs nhưng vẫn quét XML thô rất nhiều (củng cố Q8: tự viết `ooxml`); escape markup Typst là nguồn lỗi lớn → bloomcast đưa text dạng chuỗi code-mode; World không đọc đĩa + evict comemo.

### 2026-12-12 — đọc code docx-handlebars 0.3.3
- Ghi chú ở `14-docx-handlebars-notes.md`. Ý chính: ~1.500 dòng; ghép run bằng đếm `{`/`}` trên toàn file (lỗi với `{` lẻ, `delText`, xóa im lặng tab/br); render handlebars thẳng trên XML thô → lặp hàng bảng phải dùng mẹo `removeTableRow`; không giới hạn zip, output không tất định. Củng cố khác biệt của bloomcast (G3 vẫn cần chạy trên template thật).

## Nhật ký kết quả spike
### 2026-12-12 — M0.1 đợt 1: bộ template mẫu của người dùng
- Bài học tổng quát ở `15-template-survey.md`; chi tiết riêng của file gốc không đưa vào repo. Khoảng 8% tag bị tách run, và các run gần như luôn khác định dạng → cảnh báo W103.
- Cả 3 kiểu đặt vòng lặp trong bảng gặp được đều đã nằm trong quy tắc scope của `04` §3.
- Phát sinh: W103/W104, formatter `checkbox`, tùy chọn xóa comment.
- Chưa kiểm được G1 (thiếu track changes/field) và G2 (chưa có LibreOffice/Docker).
