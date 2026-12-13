# Khảo sát template thật (M0.1): bài học tổng quát

> English (bản gốc): [../../en/notes/template-survey.md](../../en/notes/template-survey.md)

> Ngày: 2026-12-12. Người dùng cung cấp một bộ template mẫu nghiệp vụ (DOCX) viết theo cú pháp bloomcast.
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

Cả 3 đều đã nằm trong quy tắc scope của `../guide/templates.md` §3; hàng chỉ chứa tag điều khiển bị xóa. Cần fixture riêng cho kiểu (1). Bảng có vòng lặp có thể nằm trong **content control bị khóa** do Google Docs sinh, nên bộ dò scope phải đi xuyên `w:sdt`.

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
- **Font:** chủ yếu Times New Roman (→ Liberation Serif trong image Gotenberg, cùng kích thước chữ). Còn gặp: font **TCVN3 cũ (`.VnTime`)**, chữ lưu theo bảng mã 8-bit cũ và chỉ đọc đúng khi có đúng font đó; và Tahoma, Segoe UI, Georgia, MS Gothic không có trong image nên bị thay (độ rộng khác → xuống dòng có thể lệch). Linter nên cảnh báo font không có trong `FontSet`, nhất là font TCVN3.

### 2.5 PDF qua LibreOffice (Gotenberg, chạy bằng podman)
- Mọi template mẫu đều chuyển được (mỗi file 2–8 trang); 9 fixture công khai chuyển hết trong khoảng 2,5 giây, kể cả PDF/A.
- Giữ được: định dạng chữ/đoạn, bảng có ô gộp, chú thích cuối trang, ảnh inline và logo, danh sách đánh số, dòng tiêu đề bảng lặp lại mỗi trang, field PAGE/NUMPAGES.
- **Đường kẻ neo dưới tiêu ngữ bị lệch**, đè lên chữ: đúng rủi ro đã ghi ở §3. Cần so với PDF in từ Word (G2) trước khi quyết định tin LibreOffice đến đâu với loại văn bản này.
- **Logo neo đè lên chữ tiêu đề** ở một header. Chuyển thẳng file template gốc cũng bị y hệt, nên lỗi do LibreOffice xử lý hình neo, không phải do bước render.
- **Trang trắng do đoạn trống làm khoảng cách:** tác giả đặt cả chục đoạn trống rồi một ngắt trang thủ công trước phụ lục. Khi vòng lặp làm bảng phía trên dài ra, các đoạn trống tràn sang trang mới rồi gặp ngắt trang, sinh trang trắng (Word cũng vậy). Ý tưởng cho linter: cảnh báo nhiều đoạn trống trước ngắt trang sau một vòng lặp, gợi ý dùng "ngắt trang trước" cho tiêu đề tiếp theo.
- **Tải (podman, 4 CPU, máy ảo Apple silicon):** DOCX khoảng 4.600 req/s với template nhỏ (p95 4 ms) và khoảng 215 req/s với bảng 1.000 dòng (p95 43 ms), khoảng 50 MB RAM. PDF bị giới hạn bởi LibreOffice: khoảng 12 req/s với file nhỏ (p50 0,6 s), khoảng 1,7 req/s với 21 trang (2,3 s). 32 client PDF cùng lúc không lỗi request nào, chỉ xếp hàng (p50 2,6 s).

## 3. Safe subset (Typst fast path)
- Template chỉ có đoạn, numbering, tab, bảng đơn, header/footer → đi được fast path. **Footnote** hiện nằm ngoài subset (`../guide/pdf.md`), nên template có footnote vẫn đi LibreOffice cho tới khi subset hỗ trợ; footnote khá phổ biến trong template thật nên nên làm sớm.
- Template có **hình neo** → LibreOffice (W201).
- **Đường kẻ ngắn dưới quốc hiệu/tiêu ngữ** thường vẽ bằng shape neo, và gần như văn bản hành chính VN nào cũng có. Nên đưa "đường kẻ ngang neo" vào subset sớm (v0.3).

## 4. Cổng
| Cổng | Kết quả |
|---|---|
| G1 | Script thô tìm đủ mọi tag, kể cả tag tách run. Cần thêm template soạn trong Word có track changes/field |
| G2 | Làm được một nửa: Gotenberg chuyển được mọi mẫu (§2.5); còn thiếu so sánh với PDF in từ Word |
| G3 | Củng cố: vòng lặp hàng, cảnh báo định dạng tag tách run, checkbox/ngày vi-VN, xóa comment |
| G4 | Chưa làm |

## 5. Việc tiếp
- Dựng 6–8 fixture tổng hợp theo §2.1–2.4. Dùng dữ liệu tự đặt, không dùng chữ hay tên field của file gốc.
- Spike M0.4 chạy trên bộ template mẫu này (giữ **ngoài repo**).
- Xin thêm template soạn trong Word để kiểm G1; xin PDF in từ Word của các mẫu để so (G2). LibreOffice đã chạy được qua podman.
