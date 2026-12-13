# Vì sao có Bloomcast, và so sánh

> English (bản gốc): [../en/comparison.md](../en/comparison.md)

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

> Thông tin giá/giấy phép kiểm chứng sơ bộ qua web ngày 12/12/2026 (nguồn ở cuối file). **Kiểm tra lại trước khi công bố công khai** — giá và giấy phép đổi thường xuyên.

## 1. Engine open-core (cạnh tranh trực tiếp)
| Sản phẩm | Nền tảng | Mô hình | Điểm yếu với người dùng |
|---|---|---|---|
| Carbone | Node + LibreOffice | Community Edition theo giấy phép riêng CCL (không phải OSI): được nhúng vào sản phẩm "giá trị gia tăng", **cấm cung cấp như dịch vụ sinh tài liệu**; tính năng Enterprise bị tắt khi không có license | Không được làm SaaS, tính năng quan trọng bị khóa |
| docxtemplater | JS (Node/browser) | Lõi mã nguồn mở; ảnh, HTML, bảng, xlsx, slides… là module trả phí: **500 €/module/năm**, gói PRO 1.250 €/năm (4 module), Enterprise 3.000 €/năm | Chi phí cao, khóa vào JS. Có fork miễn phí của image module nhưng thiếu tính năng |

## 2. Thư viện mở nhưng hẹp
| Sản phẩm | Nền tảng | Giấy phép | Ghi chú |
|---|---|---|---|
| docxtpl (python-docx-template) | Python, Jinja2 | LGPL-2.1 | Khá đầy đủ (RichText, subdoc, RTL), bản 0.20.0 (12/2024) có CLI template+JSON. Chỉ Python, không có service. Có fork viết lại `docxtpl-ng` (MIT, alpha) |
| poi-tl | Java (Apache POI) | Apache-2.0 | Mạnh trong hệ Java (ảnh, bảng, biểu đồ), bản 1.12.x — đối thủ chính nếu nhắm dev Java |
| **docx-handlebars** | **Rust** (WASM, npm, Deno) | MIT | **Gần nhất về kỹ thuật**: Rust + cú pháp Handlebars + WASM, tự gộp tag bị tách run. Nhưng nhỏ: một người duy trì, v0.3.3 (11/2025), dùng crate `handlebars` nguyên bản (không có quy tắc scope đoạn/hàng/bảng, lặp hàng bảng phải dùng mẹo `{{removeTableRow}}`), không có linter/schema, không có formatter VN, không có server/PDF |
| docxide-template | Rust | MIT | Sinh struct Rust type-safe từ `{placeholder}` lúc biên dịch. Chỉ thay biến, không lặp/điều kiện/ảnh. Khác phân khúc |
| easy-template-x | TypeScript | MIT | Nhẹ, ít tính năng |
| XDocReport, docx4j | Java | — | Cũ, phức tạp |
| JasperReports | Java | — | Thiết kế bằng công cụ riêng, không phải Word |
| pdfme, Typst | JS / Rust | — | Sinh PDF từ template riêng, không phải Word |

## 3. Thương mại
Docmosis, Aspose.Words, Windward, Foxit Document Generation, Adobe Document Generation, Syncfusion, Apryse/Nutrient.

## 4. SaaS API
DocuGenerate, PDFMonkey, APITemplate, CraftMyPDF, PDF Generator API, DocRaptor… Phần lớn dựa trên HTML hoặc trình kéo thả, trả phí theo số tài liệu.

## 5. Mảnh ghép (không phải đối thủ — dùng lại)
| Mảnh | Giấy phép | Vai trò với Bloomcast |
|---|---|---|
| **office2pdf** | Apache-2.0 | Thư viện Rust thuần chuyển DOCX/XLSX/PPTX → PDF **qua Typst** (typst 0.15), không cần LibreOffice/Chromium/Docker; có WASM, PDF/A-2b, CLI. v0.11.1 (23/11/2026), ~21 bản phát hành từ 02/2026. **Tài liệu tham khảo chính** cho backend Typst tự viết, và chuẩn so sánh trong spike — xem [ADR-0004](../adr/0004-pdf-converters.md) |
| **Gotenberg** | MIT | API Docker bọc Chromium + LibreOffice. Bản 8.x (8.30.x); image đầy đủ ~669 MiB, biến thể chỉ LibreOffice ~422 MiB. Image chính thức là `gotenberg/gotenberg` (repo `thecodingmachine/gotenberg` đã deprecated) → converter dự phòng |
| **Typst** | Apache-2.0 | Bộ dàn trang Rust, dùng được như thư viện (implement trait `World`, hoặc qua `typst-as-lib`). API đổi giữa các bản → phải pin `typst`, `typst-pdf`, `typst-kit` cùng phiên bản |
| **docx-rs** | MIT | Đọc/ghi DOCX mức cao; office2pdf dùng bản fork `office2pdf-docx-rs` |

## Khoảng trống
| Khoảng trống | Ai đang bỏ ngỏ | Bloomcast làm gì |
|---|---|---|
| Đủ tính năng + mở thật + được làm SaaS | Carbone, docxtemplater | Apache-2.0, không paywall |
| Một engine cho nhiều ngôn ngữ | Hầu hết (docx-handlebars có WASM nhưng tính năng mỏng) | Lõi Rust + binding/WASM |
| Linter, schema, báo lỗi đúng vị trí | Tất cả | Là tính năng hạng nhất |
| Quy tắc scope rõ ràng (inline/đoạn/hàng/bảng) | docx-handlebars, docxide | Đặc tả ở `guide/templates.md` §3 |
| PDF nhẹ, nhanh, không cần LibreOffice **gắn với engine template** | Engine template đều dựa LibreOffice; office2pdf thì không có template | Ghép engine template + office2pdf, router chọn backend theo lint report |
| Bản địa hóa VN | Thư viện nước ngoài | Formatter + font + template mẫu VN |

## Kết luận định vị (sau research 12/2026)
- Ý tưởng "lõi Rust + WASM + Handlebars cho DOCX" **không còn mới** (docx-handlebars). Khác biệt thật nằm ở: **linter + JSON Schema + quy tắc scope + formatter VN + server/PDF trọn gói + fidelity test công khai**.
- Bài toán khó nhất về kỹ thuật (DOCX→PDF không LibreOffice) **đã có người làm tốt dưới Apache-2.0** → Bloomcast tự viết nhưng đọc code của họ để làm theo, không mò từ đầu (ADR-0004).


## Nguồn
- Carbone CCL: [carbone.io licensing](https://carbone.io/documentation/developer/on-premise-installation/licensing.html), [LICENSE trên unpkg](https://unpkg.com/carbone@3.8.2/LICENSE.md)
- docxtemplater: [pricing](https://docxtemplater.com/pricing), [new pricing plans](https://docxtemplater.com/articles/new-pricing-plans)
- docxtpl: [PyPI](https://pypi.org/project/docxtpl/), [docxtpl-ng](https://pypi.org/project/docxtpl-ng/)
- poi-tl: [Maven](https://mvnrepository.com/artifact/com.deepoove/poi-tl)
- docx-handlebars: [docs.rs](https://docs.rs/crate/docx-handlebars/latest)
- docxide-template: [docs.rs](https://docs.rs/crate/docxide-template/latest)
- office2pdf: [docs.rs](https://docs.rs/crate/office2pdf/latest), [GitHub](https://github.com/developer0hye/office2pdf)
- Gotenberg: [releases](https://github.com/thecodingmachine/gotenberg/releases), [pkg.go.dev](https://pkg.go.dev/github.com/gotenberg/gotenberg/v8)
- Typst as library: [typst-as-lib](https://docs.rs/crate/typst-as-lib/latest), [typst-as-library demo](https://github.com/tfachmann/typst-as-library)
