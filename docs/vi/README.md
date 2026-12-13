# bloomcast — Tài liệu dự án

> English (bản gốc): [../README.md](../README.md)

> Engine template Office mã nguồn mở thật sự: đủ tính năng không paywall, chạy mọi ngôn ngữ, có linter và schema cho người soạn template.

## Thứ tự đọc

| # | Tài liệu | Nội dung |
|---|---|---|
| 01 | [Tầm nhìn & định vị](01-vision.md) | Bài toán, người dùng, khác biệt, phạm vi, giấy phép |
| 02 | [Đối thủ](02-competitors.md) | Bản đồ sản phẩm hiện có, khoảng trống |
| 03 | [Kiến trúc](03-architecture.md) | Các tầng, luồng xử lý, cấu trúc repo, công nghệ |
| 04 | [Đặc tả cú pháp template](04-template-syntax.md) | Biến, vòng lặp, điều kiện, formatter, ảnh… |
| 05 | [Render engine](05-rendering-engine.md) | Xử lý OOXML, giữ format, compile/cache |
| 06 | [Converter & PDF](06-converters.md) | Trait Converter, Typst fast path, LibreOffice, plugin |
| 07 | [API & SDK](07-api.md) | REST API của server, API thư viện các ngôn ngữ |
| 08 | [Kiểm thử & độ trung thực](08-testing-fidelity.md) | Fixture, so sánh ảnh, benchmark |
| 09 | [Lộ trình](09-roadmap.md) | Milestone v0.1 → v1.0, tiêu chí hoàn thành |
| 10 | [Câu hỏi mở & rủi ro](10-open-questions.md) | Việc cần quyết, việc cần kiểm chứng, nhật ký research/spike |
| 11 | [Đánh giá khả thi](11-feasibility.md) | Kỹ thuật, thị trường, nguồn lực, pháp lý; cổng go/no-go sau M0 |
| 12 | [Kế hoạch phát triển](12-development-plan.md) | M0 và v0.1 chia theo đợt việc, khung v0.2–v0.3 |
| 13 | [Ghi chú code office2pdf](13-office2pdf-notes.md) | Bài học cho backend Typst tự viết |
| 14 | [Ghi chú code docx-handlebars](14-docx-handlebars-notes.md) | Ghép run, lỗi cần tránh, bài học cho core |
| 15 | [Khảo sát template thật](15-template-survey.md) | Kết quả M0.1: cú pháp đang dùng, vòng lặp bảng, run tách, safe subset |
| — | [ADR](adr/) | Các quyết định kiến trúc đã chốt |

## Ngôn ngữ
- **Bản tiếng Anh (`docs/`) là bản gốc.** Bản tiếng Việt nằm ở `docs/vi/`, cùng tên file.
- Sửa bản tiếng Anh trước, rồi cập nhật bản tiếng Việt trong cùng thay đổi. Nếu hai bản lệch nhau, bản tiếng Anh đúng.

## Thuật ngữ

- **Template**: file Office (DOCX/XLSX/PPTX) có chứa tag.
- **Tag**: đoạn `{{ ... }}` trong template, được engine thay bằng dữ liệu.
- **Compile**: parse template thành cấu trúc trung gian (IR), làm một lần, cache lại.
- **Render**: điền dữ liệu vào IR, ghi ra file Office.
- **Convert**: chuyển file Office đã render sang PDF.
- **Safe subset**: tập tính năng Word mà đường nhanh (Typst) hỗ trợ đầy đủ.
- **Run**: đơn vị đoạn chữ cùng định dạng trong OOXML (`<w:r>`).
