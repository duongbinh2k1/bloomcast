# Tài liệu Bloomcast

> English (bản gốc): [../en/README.md](../en/README.md)

Bloomcast điền dữ liệu JSON vào template Office (DOCX, XLSX, PPTX) soạn bằng Word, Excel hay PowerPoint, trả về tài liệu đã điền hoặc PDF, giữ nguyên định dạng của template.

## Hướng dẫn

| Tài liệu | Nội dung |
|---|---|
| [Bắt đầu](guide/getting-started.md) | Cài đặt, viết template đầu tiên, render bằng CLI, server hoặc code |
| [Cú pháp template](guide/templates.md) | Biến, vòng lặp, điều kiện, formatter, ảnh, mã QR, rich text, phép tính, bảng tính, slide, mã lỗi, JSON Schema. **Nguồn chuẩn cho parser.** |
| [API và SDK](guide/api.md) | Server REST, template lưu trữ, batch job, Node, Python, WASM, CLI |
| [Xuất PDF](guide/pdf.md) | Converter, đường nhanh Typst và safe subset, LibreOffice qua Gotenberg, font |

## Tham khảo

| Tài liệu | Nội dung |
|---|---|
| [Thiết kế](DESIGN.md) | Kiến trúc, pipeline compile và render, bẫy OOXML, giới hạn an toàn |
| [Kiểm thử và độ trung thực](testing.md) | Fixture golden, điểm so sánh hình ảnh với Word, fuzzing, benchmark |
| [Vì sao có Bloomcast, và so sánh](comparison.md) | Bài toán, định vị, các engine và thư viện khác |
| [Lộ trình](../ROADMAP.md) | Milestone, cổng phát hành, câu hỏi mở và rủi ro (tiếng Anh) |
| [Bản ghi quyết định](../adr/) | Các quyết định kiến trúc đã chốt (tiếng Anh) |

## Ghi chú nghiên cứu

| Ghi chú | Nội dung |
|---|---|
| [office2pdf](notes/office2pdf.md) | Đọc code DOCX → Typst của office2pdf, và bài học khi tự viết backend |
| [docx-handlebars](notes/docx-handlebars.md) | Cách một engine khác ghép run bị tách, và các lỗi cần tránh |
| [Template thật](notes/template-survey.md) | Bài học chung từ template nghiệp vụ thật (không giữ chi tiết cụ thể) |

## Ngôn ngữ

Bản tiếng Anh là bản gốc. Bản tiếng Việt ở `docs/vi/` có cùng tên file; sửa bản tiếng Anh trước và bản tiếng Việt trong cùng thay đổi. Nếu hai bản lệch nhau, bản tiếng Anh đúng. Bản ghi quyết định và lộ trình chỉ có tiếng Anh.

## Thuật ngữ

- **Template**: file Office (DOCX, XLSX, PPTX) có chứa tag.
- **Tag**: đoạn `{{ … }}` trong template, được engine thay bằng dữ liệu.
- **Compile**: parse template thành cấu trúc trung gian (IR); làm một lần, cache lại.
- **Render**: điền dữ liệu vào IR, ghi ra file Office.
- **Convert**: chuyển file Office đã render sang PDF.
- **Safe subset**: các tính năng Word mà đường nhanh Typst dàn trang được; phần còn lại đi qua LibreOffice.
- **Run**: đoạn chữ cùng một định dạng trong OOXML (`<w:r>`).
