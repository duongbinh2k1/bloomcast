# 09 — Lộ trình

> English (bản gốc): [../09-roadmap.md](../09-roadmap.md)

> Chi tiết từng đợt việc ở [12-development-plan.md](12-development-plan.md); cổng go/no-go ở [11-feasibility.md](11-feasibility.md) §5.

## M0 — Spike & khảo sát (2 tuần)
- [x] Thu thập 5–10 template thật (hợp đồng, hóa đơn, báo giá, biên bản, công văn). Đợt 1 đã nhận 4 file → `15-template-survey.md`; còn thiếu file soạn trong Word có track changes/field.
- [x] Thử poi-tl, docxtpl, docxtemplater (free), Carbone CE, docx-handlebars → ghi tính năng thiếu.
- [x] Spike office2pdf + Gotenberg trên template thật, so PDF với Word → chốt safe subset.
- [x] Đọc code office2pdf → `13-office2pdf-notes.md`.
- [x] Đọc code docx-handlebars (gộp run) → `14-docx-handlebars-notes.md`.
- [x] Spike chuẩn hóa run trên template thật.
- [ ] Chốt tên dự án (`bloomcast` đã bị chiếm trên crates.io), kiểm tra trùng tên crate/npm/pypi (Q1; `bloomcast` là tên tạm).

**Xong khi**: có báo cáo spike trong `10-open-questions.md`, cổng G1–G4 có kết quả.

## v0.1 — Dùng được
- [x] Workspace Rust: `ooxml`, `core`, `cli`.
- [x] Biến, `??`, each (inline/đoạn/hàng), if/else/unless, comment.
- [x] Formatter: money, number, date, words (vi), upper/lower/title, default, checkbox.
- [x] Ảnh (đoạn riêng + thay ảnh mẫu qua alt text).
- [x] Header/footer.
- [x] Cảnh báo W103 (tag tách run khác định dạng), W104 + `strip_comments`.
- [x] Lỗi có vị trí.
- [x] Binding Node (napi-rs).
- [x] Server tối thiểu: `POST /v1/render` (inline template) + Gotenberg → PDF; docker compose.
- [x] Fixture + XML golden test.

## v0.2 — Trải nghiệm người soạn
- [x] Linter đầy đủ + JSON Schema (kiểm dữ liệu, W105 track changes, W201 từ backend PDF trong server).
- [x] Quản lý template có version trên server, `/lint`, `/schema`, OpenAPI.
- [x] Binding Python, WASM; preview trong browser (demo page).
- [x] Visual regression test + báo cáo fidelity (`bloomcast-fidelity`; còn thiếu PDF tham chiếu từ Word cho các fixture).
- [x] Lặp nhiều hàng/bảng, `pagebreak`, lặp section (`scope="section"`), strict mode.
- [ ] Backend Typst tự viết (tham khảo office2pdf, ADR-0006) cho safe subset, thử nghiệm qua `engine=typst`.

## v0.3 — Đường nhanh
- [x] `bloomcast-convert` + trait Converter + Router (làm sớm, ở S9/T6).
- [x] Router tự chọn backend; safe subset đo theo office2pdf; W201 trong linter. (`engine=auto` lùi từ Typst sang backend sau; W201 trong `/v1/lint` của server; so với office2pdf xem `08-testing-fidelity.md`.)
- [x] Batch job + webhook (`/v1/jobs`, trong bộ nhớ, ADR-0007).
- [x] Template con (`{{> ten}}`, fixture `sub-templates`).

## v1.0
- [x] XLSX: tag trong ô giữ kiểu giá trị, lặp/điều kiện theo hàng, công thức, ô gộp, defined name và table đi theo hàng (fixture `spreadsheet-report`).
- [x] PPTX: tag trong text slide và ghi chú, lặp dòng bảng, ảnh thay qua alt text, slide lặp hoặc xóa bằng `scope="slide"` (fixture `presentation-slides`).
- [x] Rich text/HTML trong DOCX (`{{~…}}`, fixture `rich-text`).
- [x] Mã QR và mã vạch Code 128 (`{{%qr x}}`, `{{%barcode x}}`, fixture `qr-barcode`).
- [x] Phép tính hạn chế: `+ - * / %` trên số thập phân chính xác, `sum`/`count`/`min`/`max`/`avg` (fixture `arithmetic`). (Gộp ô dọc trong vòng lặp hàng, `merge=`, đã làm sớm: fixture `table-vertical-merge`.)
- [ ] Plugin Microsoft Graph.
- [ ] Bộ template mẫu VN, docs site, SDK Java (WASM + REST client).

## Sau v1 (ý tưởng)
- AI gợi ý tag từ một tài liệu đã điền sẵn → sinh template + schema.
- Word add-in chèn tag/xem trước.
- Tích hợp ký số.
