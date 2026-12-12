# ADR-0003: Cú pháp kiểu Handlebars với `{{ }}`

> English (bản gốc): [../../adr/0003-syntax-handlebars-like.md](../../adr/0003-syntax-handlebars-like.md)

- Trạng thái: Chấp nhận (xem lại sau test người dùng)
- Ngày: 2026-12-12

## Bối cảnh
Người soạn template là người nghiệp vụ; dev cần cú pháp quen thuộc. `{ }` đơn dễ đụng nội dung thật.

## Quyết định
- Delimiter mặc định `{{ }}`, cấu hình được.
- Khối: `{{#each}}`, `{{#if}}`, `{{else}}`, `{{/...}}`; biến phụ `@index`, `@first`…
- Formatter dạng pipe `|` (lấy từ Jinja/Liquid) vì dễ đọc với người không phải dev.
- Ảnh `{{%...}}`, rich text `{{~...}}`, comment `{{! }}`, partial `{{> }}`.
- Không cho gọi hàm tùy ý, không truy cập file/mạng từ template.

## Hệ quả
- Đặc tả ở `04-template-syntax.md`.
- Không tương thích 100% Handlebars; ghi rõ khác biệt trong docs.
