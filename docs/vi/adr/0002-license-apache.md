# ADR-0002: Giấy phép Apache-2.0, không open-core

> English (bản gốc): [../../adr/0002-license-apache.md](../../adr/0002-license-apache.md)

- Trạng thái: Chấp nhận
- Ngày: 2026-12-12

## Bối cảnh
Đối thủ chính dùng open-core hoặc giấy phép riêng cấm SaaS. Đây là nỗi khó chịu lớn nhất của người dùng và là lý do dự án tồn tại.

## Quyết định
Toàn bộ engine, binding, server, converter mở theo Apache-2.0. Không khóa tính năng sau paywall. Không giới hạn việc chạy như dịch vụ.

## Hệ quả
- Lợi thế định vị rõ ràng.
- Bền vững tài chính phải đến từ sponsor, dịch vụ hỗ trợ/tùy biến, hoặc bản cloud host — không từ tính năng đóng.
- Plugin cho backend thương mại (Aspose…) chỉ là adapter, không đóng gói phần mềm thương mại.
