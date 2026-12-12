# 15 — Khảo sát template thật (M0.1): bài học tổng quát

> English (bản gốc): [../15-template-survey.md](../15-template-survey.md)

> Ngày: 2026-12-12. Người dùng cung cấp một bộ template mẫu nghiệp vụ (DOCX) viết theo cú pháp docgen.
> **Quy tắc:** file gốc và mọi chi tiết riêng của chúng (lĩnh vực, tên mẫu, tên field, nội dung chữ) **không** đưa vào repo. Tài liệu này chỉ ghi bài học tổng quát. Ví dụ trong tài liệu là ví dụ tự đặt. Fixture công khai sẽ là bản tổng hợp lại theo các mẫu hình bên dưới.

## 1. Tổng quan
- Các file DOCX được **xuất từ Google Docs**.
- Khoảng **8% số tag bị Word/Google tách qua nhiều run**, dù Google Docs khi xuất đã gộp run rất mạnh. Template soạn trực tiếp trong Word sẽ có tỉ lệ cao hơn.
- Bố cục gặp được:
  - bảng nhiều (gộp ô ngang, tô nền dày, không có bảng lồng);
  - numbering, tab;
  - header/footer có tag;
  - footnote, comment;
  - content control;
  - hình neo (logo, đường kẻ, khung);
  - ký hiệu checkbox ☐☒.

## 2. Phát hiện

### 2.1 Vòng lặp trong bảng: 3 kiểu người soạn hay dùng
1. Tag mở và tag đóng nằm ở **hai hàng riêng**, hàng mẫu ở giữa.
2. Mở ở ô đầu, đóng ở ô cuối của **cùng một hàng**.
3. **Inline** trong một đoạn trong ô.

Cả 3 đều đã nằm trong quy tắc scope của `04` §3; hàng chỉ chứa tag điều khiển bị xóa. Cần fixture riêng cho kiểu (1). Bảng có vòng lặp có thể nằm trong **content control bị khóa** do Google Docs sinh, nên bộ dò scope phải đi xuyên `w:sdt`.

### 2.2 Tag bị tách run: các run gần như luôn khác định dạng
Gần như mọi tag bị tách đều trải qua các run có `rPr` khác nhau. Các mẫu hình gặp được:

| Run chứa `{{` | Run chứa tên | Quy tắc "giữ run đầu" |
|---|---|---|
| thường | **đậm**, cỡ lớn hơn | mất đậm — sai |
| thường | *nghiêng*, màu | mất nghiêng — sai |
| nghiêng | font khác, cỡ nhỏ (rác định dạng) | đúng |
| thường | font khác (rác) | đúng |

Không quy tắc tự động nào đúng hết. Quyết định: giữ quy tắc run đầu, thêm cảnh báo **W103** báo vị trí kèm hai `rPr`, test hồi quy theo 4 mẫu hình trên.
Người soạn hay **tô màu tag** để dễ thấy, nên output giữ màu đó. Engine không tự đổi màu; điều này ghi vào hướng dẫn viết template.

### 2.3 Nhu cầu formatter/dữ liệu
| Nhu cầu | Đề xuất |
|---|---|
| Checkbox từ boolean | formatter `checkbox` (☒/☐). Đã thêm vào `04`. Lưu ý font ký hiệu |
| Ngày tách thành 3 field ngày/tháng/năm | dùng `date` theo mẫu trên một field |
| Số thứ tự trong vòng lặp | `{{@number}}` |
| Công thức cột, dòng tổng | không làm trong v0.1; hệ thống gọi tính sẵn. Ghi nhận nhu cầu `sum` cho v1 |

### 2.4 Đặc điểm file
- **DOCX xuất từ Google Docs:**
  - có `customXML/` của Google, không có `docProps/app.xml`;
  - **font nhúng `.ttf` không mã hóa** (vài trăm KB);
  - `<w:rtl w:val="0"/>` trên mọi run;
  - `sdt` gắn tag `goog_rdk_*`.

  Engine giữ nguyên byte các part này. Converter có thể dùng font nhúng khi dựng `FontSet`.
- **Comment nội bộ** trong template có thể lộ ra văn bản gửi đi → **W104** + tùy chọn render `strip_comments`.
- **Khổ giấy:** file từ Google Docs hay là Letter thay vì A4 → lint thông tin.
- Không gặp track changes, field code, bảng lồng → **chưa đủ điều kiện kiểm G1**.

## 3. Safe subset (Typst fast path)
- Template chỉ có đoạn, numbering, tab, bảng đơn, header/footer → đi được fast path. **Footnote** hiện nằm ngoài subset (`06-converters.md`), nên template có footnote vẫn đi LibreOffice cho tới khi subset hỗ trợ; footnote khá phổ biến trong template thật nên nên làm sớm.
- Template có **hình neo** → LibreOffice (W201).
- **Đường kẻ ngắn dưới quốc hiệu/tiêu ngữ** thường vẽ bằng shape neo, và gần như văn bản hành chính VN nào cũng có. Nên đưa "đường kẻ ngang neo" vào subset sớm (v0.3).

## 4. Cổng
| Cổng | Kết quả |
|---|---|
| G1 | Script thô tìm đủ mọi tag, kể cả tag tách run. Cần thêm template soạn trong Word có track changes/field |
| G2 | Chưa chạy (chưa có LibreOffice/Docker) |
| G3 | Củng cố: vòng lặp hàng, cảnh báo định dạng tag tách run, checkbox/ngày vi-VN, xóa comment |
| G4 | Chưa làm |

## 5. Việc tiếp
- Dựng 6–8 fixture tổng hợp theo §2.1–2.4. Dùng dữ liệu tự đặt, không dùng chữ hay tên field của file gốc.
- Spike M0.4 chạy trên bộ template mẫu này (giữ **ngoài repo**).
- Xin thêm template soạn trong Word để kiểm G1; cài LibreOffice hoặc Docker cho M0.2/M0.3.
