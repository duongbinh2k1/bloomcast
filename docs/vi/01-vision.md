# 01 — Tầm nhìn & định vị

> English (bản gốc): [../01-vision.md](../01-vision.md)

## Bài toán
Doanh nghiệp cần sinh hàng loạt tài liệu từ dữ liệu: hợp đồng, hóa đơn, báo giá, biên bản, công văn, báo cáo. Cách phổ biến nhất mà người nghiệp vụ tự kiểm soát được là **soạn template trong Word**, dev chỉ gửi dữ liệu JSON.

Hiện trạng:
- Các engine tốt đều **open-core**: phần lõi miễn phí, các tính năng thực tế cần (ảnh, bảng động, HTML, xlsx, biểu đồ) phải trả phí, hoặc giấy phép cấm làm SaaS.
- Thư viện mở hoàn toàn thì bị khóa vào một ngôn ngữ (Python, Java…) hoặc thiếu tính năng.
- Bước chuyển PDF phụ thuộc LibreOffice: nặng (~1GB image), chậm (giây/tài liệu), đôi khi lệch format so với Word.
- Trải nghiệm người soạn template kém: lỗi khó hiểu, không biết dữ liệu cần gửi gì.

## Định vị
> **Engine template Office mã nguồn mở thật sự — đủ tính năng, không paywall, một engine chạy mọi ngôn ngữ, có linter và schema cho người soạn template.**

## Người dùng
| Vai trò | Nhu cầu |
|---|---|
| Người soạn template (nghiệp vụ, pháp chế, kế toán) | Soạn trong Word, biết ngay template sai ở đâu, xem trước kết quả |
| Developer | Thư viện nhúng được vào stack của mình, hoặc service gọi REST; biết chính xác JSON cần gửi |
| DevOps | Image nhẹ, scale ngang, ổn định khi chạy batch |

## Các trụ khác biệt
1. **Mở thật**: Apache-2.0, mọi tính năng miễn phí, được phép chạy như SaaS.
2. **Một engine, mọi nơi**: lõi Rust → Node, Python, Java, browser (WASM), server.
3. **Trải nghiệm người soạn template**: linter chỉ đúng vị trí lỗi, tự sinh JSON Schema từ template, preview.
4. **Độ trung thực minh bạch**: bộ test so sánh ảnh công khai, báo cáo tính năng nào được hỗ trợ.
5. **Bản địa hóa Việt Nam**: đọc số thành chữ, tiền VND, ngày tháng, font tiếng Việt, PDF/A, bộ template mẫu.
6. *(Sau)* **AI hỗ trợ tạo template** từ một tài liệu đã điền sẵn.

## Phạm vi
**Trong phạm vi**
- Điền dữ liệu vào DOCX (v0), XLSX/PPTX (v1).
- Xuất DOCX và PDF (qua converter có thể thay thế).
- Thư viện + service tự host.

**Ngoài phạm vi (ít nhất đến v1)**
- Trình soạn thảo WYSIWYG riêng (người dùng dùng Word).
- Tự viết bộ dàn trang docx→PDF đầy đủ (xem ADR-0004).
- Chữ ký số, quy trình phê duyệt, e-sign (có thể tích hợp qua plugin sau).
- Đọc/trích xuất dữ liệu từ tài liệu.

## Giấy phép
Apache-2.0 (xem [ADR-0002](adr/0002-license-apache.md)).
