---
layout: home
title: Bloomcast
hero:
  name: Bloomcast
  text: Điền JSON vào template Office, giữ nguyên định dạng.
  tagline: Template do chính người phụ trách tài liệu soạn bằng Word, Excel hay PowerPoint. Dev chỉ gửi JSON. Kết quả là DOCX, XLSX, PPTX hoặc PDF trong vài mili giây.
  actions:
    - theme: brand
      text: Bắt đầu nhanh
      link: /vi/guide/quickstart
    - theme: alt
      text: Dùng thử trên trình duyệt
      link: /vi/demo
    - theme: alt
      text: Cú pháp template
      link: /vi/guide/templates
    - theme: alt
      text: GitHub
      link: https://github.com/duongbinh2k1/bloomcast
features:
  - title: Giữ nguyên định dạng
    details: Phần không đụng tới được ghi lại nguyên từng byte. Tag bị Word tách thành nhiều run được ghép lại trước, nên tag in đậm thì chữ in ra cũng đậm.
    link: /vi/DESIGN
  - title: Vòng lặp theo đúng cấu trúc tài liệu
    details: Lặp trong một dòng bảng thì lặp dòng, qua nhiều đoạn thì lặp đoạn, với scope="slide" thì lặp slide. Công thức và ô gộp trong bảng tính đi theo dòng.
    link: /vi/guide/templates
  - title: Lỗi chỉ đúng chỗ
    details: lint nêu rõ part, đoạn, bảng, ô. schema cho dev biết cần gửi JSON gì; dữ liệu được kiểm tra trước khi render.
    link: /vi/guide/templates
  - title: PDF nhanh, không cần LibreOffice
    details: Backend Typst chạy trong tiến trình vẽ một trang nhỏ trong khoảng 16 ms. Tài liệu ngoài subset tự chuyển sang LibreOffice.
    link: /vi/guide/pdf
  - title: Một engine, mọi ngôn ngữ
    details: Lõi Rust sau CLI, server REST, Node, Python, Java và WASM, kết quả giống nhau từng byte.
    link: /vi/guide/api
  - title: Ưu tiên tiếng Việt
    details: Đọc số thành chữ, VND, ngày tháng, dấu tiếng Việt đúng chuẩn, bên cạnh en-US. Apache-2.0, không giữ lại tính năng nào.
    link: /vi/guide/templates
---

Bloomcast điền dữ liệu JSON vào template Office (DOCX, XLSX, PPTX) soạn bằng Word, Excel hay PowerPoint, trả về tài liệu đã điền hoặc PDF, giữ nguyên định dạng của template.

## Hướng dẫn

| Tài liệu | Nội dung |
|---|---|
| [Bắt đầu nhanh](guide/quickstart.md) | Cài đặt, viết template đầu tiên, render bằng CLI, server hoặc code |
| [Cú pháp template](guide/templates.md) | Biến, vòng lặp, điều kiện, formatter, ảnh, mã QR, rich text, phép tính, bảng tính, slide, mã lỗi, JSON Schema. **Nguồn chuẩn cho parser.** |
| [API và SDK](guide/api.md) | Server REST, template lưu trữ, batch job, Node, Python, Java, WASM, CLI |
| [Xuất PDF](guide/pdf.md) | Converter, đường nhanh Typst và safe subset, LibreOffice qua Gotenberg, font |

## Tham khảo

| Tài liệu | Nội dung |
|---|---|
| [Thiết kế](DESIGN.md) | Kiến trúc, pipeline compile và render, bẫy OOXML, giới hạn an toàn |
| [Kiểm thử và độ trung thực](testing.md) | Fixture golden, điểm so sánh hình ảnh với Word, fuzzing, benchmark |
| [Vì sao có Bloomcast, và so sánh](comparison.md) | Bài toán, định vị, các engine và thư viện khác |
| [Lộ trình](../ROADMAP.md) | Milestone, cổng phát hành, câu hỏi mở và rủi ro (tiếng Anh) |
| [Bản ghi quyết định](../adr/index.md) | Các quyết định kiến trúc đã chốt (tiếng Anh) |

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
