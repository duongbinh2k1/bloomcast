# ADR-0006: Tự viết backend DOCX→Typst, tham khảo code office2pdf

> English (bản gốc): [../../adr/0006-own-typst-backend-reference-office2pdf.md](../../adr/0006-own-typst-backend-reference-office2pdf.md)

- Trạng thái: Chấp nhận
- Ngày: 2026-12-12
- Thay thế: [ADR-0005](0005-fast-path-reuse-office2pdf.md) (dùng office2pdf như dependency)
- Giữ nguyên hướng của: [ADR-0004](0004-pluggable-converter.md) điểm 2 (tự viết phần DOCX → mô hình trung gian → Typst)

## Bối cảnh
office2pdf (Apache-2.0) đã giải bài toán DOCX/XLSX/PPTX → PDF qua Typst. Ba cách dùng lại đã xét:
1. Dependency: không chủ động sửa được, kéo theo phần thừa (XLSX/PPTX, CLI, `docx-rs` bản fork, `umya-spreadsheet`…).
2. Vendor (copy mã vào repo): sửa được nhưng phải gánh toàn bộ mã của người khác, khó hiểu sâu, dễ lệch kiến trúc.
3. **Đọc code để học, tự viết theo kiến trúc của bloomcast.**

bloomcast cần backend Typst gắn chặt với linter (safe subset, W201) và có thể sửa/mở rộng thoải mái về sau. Sở hữu mã nguồn quan trọng hơn tiết kiệm thời gian ban đầu.

## Quyết định
1. Tự viết backend `typst` trong `bloomcast-convert` (module `convert::typst`, tách crate riêng nếu lớn):
   ```
   DOCX đã render → crate ooxml của bloomcast → DocModel (chỉ safe subset) → mã Typst → typst crate → PDF
   ```
2. **Dùng chung lớp `ooxml` với core** thay cho `docx-rs`. Linter và converter cùng một bộ nhận diện tính năng → W201 của linter khớp chính xác với cái converter hỗ trợ.
3. **Chỉ làm DOCX và chỉ safe subset**; tính năng ngoài subset → router chuyển sang Gotenberg. Mở rộng subset dần theo fixture.
4. Gọi Typst trực tiếp (tự implement trait `World`: font từ `FontSet`, không đọc file/mạng), pin `typst` + `typst-pdf` cùng phiên bản.
5. Đọc code office2pdf như tài liệu tham khảo cho: cách ánh xạ style/numbering/bảng/section/header-footer sang Typst, cách dựng `World`, xử lý font, các trường hợp biên mà họ đã gặp (danh sách hạn chế trong README của họ). Ghi lại điều học được ở `docs/13-office2pdf-notes.md` trong M0.

## Quy tắc tham khảo code (giấy phép)
- Đọc, học ý tưởng, viết lại theo kiến trúc bloomcast: tự do.
- Nếu chép **nguyên văn** một đoạn đáng kể từ dự án Apache-2.0/MIT (office2pdf, docx-handlebars…): ghi nguồn + giữ thông báo bản quyền/giấy phép ở đầu file đó.
- docxtpl (LGPL-2.1), Carbone (CCL): chỉ tham khảo ý tưởng, **không chép code**.

## Hệ quả
- Sở hữu toàn bộ mã, kiến trúc thống nhất, không phụ thuộc nhịp phát hành của dự án khác, nhẹ hơn (không kéo `docx-rs`, XLSX/PPTX).
- Tốn công hơn dependency/vendor: ước lượng **6–10 tuần** cho safe subset ở `06-converters.md`, nhưng nhanh hơn nhiều so với tự mò vì có bản tham khảo chạy được.
- Đường nhanh PDF: **thử nghiệm ở v0.2, ổn định ở v0.3** (như lộ trình gốc). v0.1 chỉ có Gotenberg.
- office2pdf vẫn hữu ích làm **chuẩn so sánh** trong spike M0 và trong visual test: nếu nó render một template đúng còn bloomcast thì không → biết chỗ cần học.
- Phải tự theo dõi thay đổi API Typst khi nâng cấp.
