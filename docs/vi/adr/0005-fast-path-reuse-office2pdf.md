# ADR-0005: Đường nhanh PDF dùng lại office2pdf thay vì tự viết DOCX→Typst

> English (bản gốc): [../../adr/0005-fast-path-reuse-office2pdf.md](../../adr/0005-fast-path-reuse-office2pdf.md)

- Trạng thái: **Đề xuất** — chờ kết quả spike M0 (chuyển "Chấp nhận" hoặc "Bác bỏ" sau spike)
- Ngày: 2026-12-12
- Liên quan: bổ sung [ADR-0004](0004-pluggable-converter.md) điểm 2 (không thay thế điểm 1 và 3)

## Bối cảnh
ADR-0004 dự định tự viết phần "đọc DOCX → mô hình trung gian → sinh mã Typst" cho một safe subset. Research 12/2026 phát hiện **office2pdf** (Apache-2.0, Rust thuần) đã làm đúng việc này và rộng hơn:
- DOCX/XLSX/PPTX → PDF qua Typst 0.15, không cần LibreOffice/Chromium/Docker.
- Hỗ trợ đoạn, định dạng inline, bảng (cả bảng nổi), textbox inline, ảnh, shape, danh sách lồng, header/footer, page setup, section; PDF/A-2b; build WASM.
- Hạn chế đã công bố: rowspan chỉ cảnh báo, không dùng language tag theo run, hyphenation tắt mặc định, căn dọc "both" rơi về top…
- Phát hành dày (21 bản từ 02/2026 đến 11/2026), nhưng còn pre-1.0 và có vẻ chủ yếu một người duy trì.

Tự viết lại phần này tốn ước tính nhiều tháng công và trùng lặp hoàn toàn với một dự án cùng giấy phép.

## Quyết định (đề xuất)
1. Backend `typst` của `bloomcast-convert` là **adapter mỏng bọc office2pdf** (dependency crate, không fork) — miễn kết quả spike đạt ngưỡng.
2. Linter của bloomcast vẫn tự xác định "safe subset" (W201) nhưng **subset được định nghĩa theo khả năng thực tế của office2pdf**, đo bằng bộ fixture của bloomcast.
3. Lỗi/thiếu sót tìm thấy → gửi issue/PR lên office2pdf trước; chỉ fork khi upstream không nhận và chặn milestone.
4. Không đưa office2pdf vào `bloomcast-core` — core vẫn không phụ thuộc Typst, để giữ WASM nhỏ.

## Tiêu chí spike để chấp nhận
- ≥ 4/5 template thật (hợp đồng, hóa đơn, báo giá, biên bản, công văn) ra PDF "chấp nhận được" khi đặt cạnh bản in từ Word: không mất nội dung, không vỡ bảng, số trang lệch ≤ 1.
- Tiếng Việt có dấu hiển thị đúng (NFC/NFD, dấu chồng) với font đóng gói.
- Thời gian chuyển ≤ 300 ms/tài liệu 5 trang trên máy dev.
- Bảng gộp ô dọc: nếu chưa hỗ trợ → ghi vào ngoài subset, không chặn.

## Hệ quả
- Đường nhanh PDF có thể kéo từ v0.3 lên **v0.2 (thử nghiệm)**.
- Phụ thuộc vào nhịp phát hành và độ bền của một dự án bên ngoài → pin phiên bản, có fixture hồi quy riêng, LibreOffice vẫn là dự phòng mặc định.
- Bus factor của office2pdf thấp → nếu dự án dừng, bloomcast có thể phải nhận duy trì một fork (chấp nhận được vì cùng Apache-2.0).
- Nếu spike thất bại: quay về phương án ADR-0004 (tự viết DOCX→Typst cho subset hẹp), có thể dùng lại phần tham khảo từ office2pdf.
