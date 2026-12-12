# 06 — Converter & PDF

> English (bản gốc): [../06-converters.md](../06-converters.md)

## Nguyên tắc
- **Không tự viết bộ dàn trang docx→PDF đầy đủ** ([ADR-0004](adr/0004-pluggable-converter.md)). Đó là viết lại Word (shaping, ngắt dòng, bảng, ngắt trang, field…), quá lớn và không tạo khác biệt.
- PDF đi qua trait `Converter`, backend thay thế được.
- **Đường nhanh**: chỉ hỗ trợ một *safe subset* các tính năng Word, dịch sang Typst. Ngoài subset → dự phòng LibreOffice.

## Trait
```rust
// crates/convert (v0.1): object-safe without async_trait.
pub trait Converter: Send + Sync {
    fn name(&self) -> &'static str;            // "libreoffice"; used by engine= and X-Docgen-Engine
    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_>; // Result<Vec<u8>, ConvertError>
}

pub struct ConvertRequest {
    pub input: InputFormat,      // Docx (later Xlsx, Pptx)
    pub output: OutputFormat,    // Pdf, PdfA2b (later Png)
}
// Planned with the Typst backend: fn supports(&self, …, lint: &LintReport) -> Support, and a FontSet.
```

`Router` chọn backend theo thứ tự ưu tiên cấu hình + `supports()`; người dùng có thể ép backend qua tham số `engine=`.

## Backend

### 1. Typst fast path (thử nghiệm v0.2, ổn định v0.3)
```
DOCX đã render → crate ooxml (docgen) → DocModel (safe subset) → mã Typst → typst crate → PDF
```
- **Tự viết**, đọc code [office2pdf](https://github.com/developer0hye/office2pdf) (Apache-2.0, đã làm DOCX → Typst) làm tài liệu tham khảo — xem [ADR-0006](adr/0006-own-typst-backend-reference-office2pdf.md). Ghi chú học được ở `13-office2pdf-notes.md` (viết trong M0).
- Dùng chung crate `ooxml` với core (không dùng `docx-rs`) → linter và converter nhận diện tính năng giống hệt nhau, W201 chính xác.
- Tự implement trait `World` của Typst: font từ `FontSet`, không đọc file/mạng; pin `typst` + `typst-pdf` cùng phiên bản.
- Sinh **mã Typst dạng văn bản** (dễ debug: dump được file `.typ` khi so fidelity). Text người dùng đưa vào dạng **chuỗi code-mode** (`#"..."`) thay vì markup để tránh cả lớp lỗi escape mà office2pdf gặp (xem `13-office2pdf-notes.md` §5).
- World không đọc đĩa, `today()` trả `None`, evict cache comemo định kỳ trên server.
- Font nạp từ `FontSet` (không đọc font hệ thống trên server). office2pdf có sẵn bộ font fallback nhúng của Typst.
- Thứ tự làm subset: trang/lề → đoạn + run (font, đậm/nghiêng, màu, căn lề) → style kế thừa → bảng (độ rộng, viền, nền, gộp ô, header lặp) → danh sách → ảnh inline → header/footer + PAGE/NUMPAGES.
- **Safe subset** (đề xuất, cần kiểm chứng bằng spike):

| Nhóm | Hỗ trợ |
|---|---|
| Trang | Khổ giấy, lề, hướng giấy (một section) |
| Chữ | Font, cỡ, đậm/nghiêng/gạch chân, màu, highlight |
| Đoạn | Căn lề (cả justify), thụt lề, khoảng cách trước/sau, line spacing, keep-with-next |
| Style | Kế thừa style đoạn/ký tự từ `styles.xml`, docDefaults |
| Danh sách | Bullet, đánh số 1 cấp và đa cấp cơ bản |
| Bảng | Độ rộng cột cố định/tự động, viền, nền ô, gộp ô ngang/dọc, lặp hàng tiêu đề |
| Ảnh | Inline |
| Header/footer | Mặc định + trang đầu khác; field PAGE, NUMPAGES |
| Ngắt trang | Thủ công |

- **Ngoài subset** (→ LibreOffice): textbox, ảnh nổi/text wrap, nhiều section, cột báo, footnote (đến khi hỗ trợ), SmartArt, biểu đồ, WordArt, field phức tạp (TOC…).
- Linter ghi cảnh báo W201 cho từng tính năng ngoài subset.
- Ưu tiên mở rộng subset theo template thật: **đường kẻ ngang neo** dưới quốc hiệu/tiêu ngữ (gần như văn bản hành chính VN nào cũng có) và **footnote** (`15-template-survey.md` §3).

### 2. LibreOffice qua Gotenberg (v0.1, mặc định ban đầu)
- Gọi `POST /forms/libreoffice/convert` của Gotenberg (MIT) qua HTTP. Image chính thức `gotenberg/gotenberg:8` (~669 MiB đầy đủ, ~422 MiB biến thể chỉ LibreOffice).
- Đóng gói font (Times New Roman, Arial, Calibri tương thích, font tiếng Việt phổ biến) vào image Gotenberg custom.
- Hỗ trợ PDF/A qua tùy chọn của Gotenberg.

### 3. Microsoft Graph (v1, plugin)
- Upload DOCX lên OneDrive/SharePoint của người dùng, rồi `GET /drive/items/{id}/content?format=pdf` → 302 tới link tải PDF. Gần Word nhất; cần tài khoản Microsoft 365 và quyền `Files.ReadWrite.All` (hoặc tương đương).
- Hạn chế đã biết (từ Microsoft Q&A, chưa có tài liệu chính thức về quota): không chuyển được file mã hóa/có sensitivity label; có báo cáo timeout ~47 s với file lớn; đôi khi lệch số trang so với Word desktop; phải chịu throttling chung của Graph.

### 4. Thương mại (plugin, người dùng tự mua license)
- Aspose.Words, v.v. — chỉ là adapter, không đóng gói.

## Font
- `FontSet` là danh sách font đóng gói kèm + font người dùng cung cấp.
- Bảng ánh xạ font thay thế (vd. Calibri → Carlito, Cambria → Caladea) dùng chung cho mọi backend.
- Linter cảnh báo font trong template không có trong `FontSet`.
- Font nhúng trong template (`word/fonts/`, Google Docs xuất dạng `.ttf` không mã hóa; Word dùng `.odttf` bị xáo byte) có thể nạp thêm vào `FontSet` cho lần render đó.
- **Tiếng Việt**: test dấu chồng (ặ, ỗ, ữ…), dựng sẵn (NFC) vs tổ hợp (NFD) — chuẩn hóa NFC khi render.

## Spike cần làm (M0)
Lấy 5–10 template thật → chạy office2pdf và Gotenberg → so cả hai với bản in từ Word. Mục đích: biết template thật dùng tính năng gì, office2pdf xử lý chúng ra sao (để học), và chốt safe subset cho bản tự viết. Ghi kết quả vào `10-open-questions.md`.
