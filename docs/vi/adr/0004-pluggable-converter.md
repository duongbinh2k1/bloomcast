# ADR-0004: Không tự viết bộ dàn trang; converter thay thế được + Typst fast path

> English (bản gốc): [../../adr/0004-pluggable-converter.md](../../adr/0004-pluggable-converter.md)

- Trạng thái: Chấp nhận
- Ngày: 2026-12-12

## Bối cảnh
LibreOffice nặng (~1GB image), chậm (giây/tài liệu), mỗi instance xử lý tuần tự, đôi khi lệch so với Word. Tự viết docx→PDF đầy đủ đồng nghĩa với viết lại bộ dàn trang của Word (shaping, ngắt dòng, bảng, ngắt trang, field…) — quá lớn. Đầu vào do người dùng soạn trong Word nên không kiểm soát được tính năng họ dùng.

## Quyết định
1. PDF đi qua trait `Converter`; backend: LibreOffice/Gotenberg (mặc định ban đầu), Typst (fast path), Microsoft Graph và thương mại (plugin).
2. Tự viết **phần đọc DOCX → mô hình trung gian → Typst** cho một *safe subset* được định nghĩa rõ; dùng Typst cho dàn trang.
3. Linter xác định template có nằm trong subset không → router chọn backend.

## Hệ quả
- Phần lớn tài liệu nghiệp vụ có thể ra PDF nhanh, nhẹ, không cần LibreOffice.
- PDF qua Typst không giống Word từng pixel → cần visual test và công bố subset.
- Vẫn phải duy trì image Gotenberg + font cho đường dự phòng.
