# 11 — Đánh giá khả thi (12/2026)

> English (bản gốc): [../11-feasibility.md](../11-feasibility.md)

> Dựa trên research bàn giấy ngày 12/12/2026 (`02-competitors.md`, `10-open-questions.md`). Chưa có spike trên template thật → mọi ước lượng là **sơ bộ**, phải xem lại sau M0.

## Kết luận
**Khả thi — nên làm, kèm điều kiện.** Rủi ro kỹ thuật lớn nhất (DOCX→PDF không cần LibreOffice) đã được giảm mạnh nhờ office2pdf. Rủi ro còn lại chủ yếu là **nguồn lực** và **khác biệt thị trường**, không phải công nghệ. Đi tiếp nếu spike M0 đạt các cổng ở cuối file.

## 1. Khả thi kỹ thuật
| Thành phần | Độ khó | Đã có tiền lệ? | Đánh giá |
|---|---|---|---|
| Đọc/ghi OOXML giữ nguyên byte | Trung bình | Có (docxtemplater, docxtpl, docx-handlebars) | Khả thi với `zip` + `quick-xml`. Phải tự viết, không dùng mô hình đầy đủ như docx-rs (xem Q8) |
| Chuẩn hóa run | Cao | Có, nhiều cách | Khó nhất phía core, nhưng thuật toán đã rõ (`05-rendering-engine.md`). Rủi ro nằm ở template thật: field, `w:sdt`, track changes → cần fixture thật sớm |
| Parser tag + biểu thức | Thấp–TB | Có | Ngữ pháp nhỏ, viết tay được trong ~1–2 tuần |
| Scope khối (inline/đoạn/hàng/bảng) | Cao | Một phần (docxtemplater có, docx-handlebars không) | Đây là **khác biệt chính**; cần test nhiều trường hợp biên |
| Sinh lại ID, ảnh, relationship | Trung bình | Có | Nhiều chi tiết nhỏ, đã liệt kê trong bảng bẫy |
| Linter + JSON Schema | Trung bình | Không có đối thủ mở làm tốt | Khả thi vì đã có cây tag; phần suy kiểu cần thiết kế cẩn thận |
| Formatter VN (số→chữ, tiền, ngày) | Thấp | Có | Việc nhỏ, giá trị cao với người dùng VN |
| PDF đường nhanh | ~~Rất cao~~ → Trung bình | **office2pdf** (tham khảo, ADR-0006) | Vẫn tự viết, có bản tham khảo chạy được. office2pdf ~105k dòng sau 10 tháng (DOCX parser ~20k, render ~43k) → chỉ làm safe subset (~8–15k dòng ước lượng). 6–10 tuần là sát, không dư. Xem `13-office2pdf-notes.md` |
| PDF dự phòng (Gotenberg) | Thấp | Có | HTTP client + image Docker + font |
| Binding Node/Python | Trung bình | napi-rs, PyO3 trưởng thành | Phần tốn công là CI build đa nền tảng, không phải code |
| WASM | Thấp–TB | docx-handlebars, office2pdf đều build được | Core thuần, không I/O → thuận lợi |
| Java | TB–Cao | Chicory/Endive AOT còn experimental | Hoãn; v1 dùng REST client |

## 2. Khả thi thị trường
- **Thị trường có thật**: docxtemplater bán module 500 €/năm, Carbone cấm SaaS ở bản miễn phí → người dùng đang trả tiền hoặc chịu giới hạn cho đúng bài toán này.
- **Đã đông hơn giả định ban đầu**: lõi Rust + Handlebars + WASM không còn độc nhất (docx-handlebars). Khác biệt phải tập trung vào:
  1. Linter + JSON Schema + báo lỗi đúng vị trí (chưa ai làm tốt).
  2. Quy tắc scope rõ ràng, đặc tả công khai.
  3. Trọn gói: template → DOCX → PDF không LibreOffice, một binary/một image nhẹ.
  4. Bản địa hóa VN — thị trường ngách nhưng không có đối thủ nghiêm túc.
- **Đề xuất cho Q2**: đi **VN trước** (tài liệu tiếng Việt ở `docs/vi/`, template mẫu VN, formatter VN) để có người dùng thật sớm; code/API và tài liệu gốc bằng tiếng Anh, sẵn để mở quốc tế sau.

## 3. Khả thi nguồn lực (ước lượng thô, 1 dev Rust có kinh nghiệm, toàn thời gian)
| Mốc | Ước lượng | Ghi chú |
|---|---|---|
| M0 spike | 2 tuần | Thu template thật, chạy đối thủ + office2pdf + Gotenberg, spike chuẩn hóa run |
| v0.1 | 10–14 tuần | Xem `12-development-plan.md` |
| v0.2 | 14–20 tuần | Linter đầy đủ, quản lý template, Python/WASM, visual test, **backend Typst tự viết** (6–10 tuần trong đó) |
| v0.3 | 6–8 tuần | Router ổn định, batch, template con |
| v1.0 | 4–6 tháng | XLSX/PPTX là khối lớn |

Làm bán thời gian (~50%) → nhân đôi. Đây là rủi ro lớn nhất: **dự án sống được hay không phụ thuộc vào việc giữ phạm vi v0.1 nhỏ** và có người dùng thật sớm.

## 4. Khả thi pháp lý
- Apache-2.0 tương thích với mọi dependency dự kiến (office2pdf Apache-2.0, typst Apache-2.0, quick-xml/zip MIT, Gotenberg MIT gọi qua HTTP).
- Font: chỉ đóng gói font có giấy phép phân phối (Carlito, Caladea, Liberation, Noto, Be Vietnam Pro…). Không đóng gói Times New Roman/Arial/Calibri.
- Tên: `bloomcast` đã bị chiếm trên crates.io → **phải đổi tên trước khi publish** (Q1).

## 5. Cổng quyết định sau M0 (go / no-go)
| Cổng | Đạt khi | Nếu không đạt |
|---|---|---|
| G1 — Chuẩn hóa run | Spike xử lý đúng tag trên ≥ 9/10 template thật (kể cả file có track changes, field) | Thu hẹp: yêu cầu template "sạch", linter báo lỗi rõ; vẫn đi tiếp |
| G2 — Fast path | ≥ 4/5 template thật ra PDF chấp nhận được qua office2pdf (không mất nội dung, không vỡ bảng, lệch ≤ 1 trang, tiếng Việt đúng) → chứng minh hướng DOCX→Typst khả thi | Vẫn làm backend Typst nhưng thu hẹp subset; Gotenberg là đường chính lâu hơn |
| G3 — Khác biệt | Thử đối thủ xác nhận ít nhất 2 trong 4 điểm khác biệt ở §2 là thật trên template VN | Cân nhắc đóng góp vào docx-handlebars thay vì làm engine riêng |
| G4 — Tên | Có tên trống trên crates.io + npm + PyPI + GitHub org | Chưa publish, vẫn code được |

G3 là cổng "có nên làm dự án riêng không" — cần trả lời trung thực.
