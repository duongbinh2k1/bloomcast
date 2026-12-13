# 12 — Kế hoạch phát triển chi tiết

> English (bản gốc): [../12-development-plan.md](../12-development-plan.md)

> Chi tiết hóa `09-roadmap.md` thành các đợt làm việc (sprint ~1–2 tuần, 1 dev). Mỗi đợt có **đầu ra kiểm chứng được**. Kế hoạch từ v0.2 trở đi chỉ ở mức khung và sẽ chi tiết hóa sau khi xong v0.1.
> Nguyên tắc: làm theo chiều dọc — sớm có đường chạy end-to-end `template.docx + data.json → out.docx` rồi mới mở rộng tính năng.

## M0 — Spike & khảo sát (2 tuần)

| # | Việc | Đầu ra |
|---|---|---|
| M0.1 | Thu 10 template thật (5 loại: hợp đồng, hóa đơn, báo giá, biên bản, công văn; ít nhất 2 file có track changes/field/bảng gộp ô). Ẩn dữ liệu thật | `fixtures/_real/` (chưa commit nếu có dữ liệu nhạy cảm) + `reference-word.pdf` in từ Word |
| M0.2 | Chạy docx-handlebars, docxtpl, docxtemplater (free), poi-tl, Carbone CE trên 5 template | Bảng so sánh trong `10-open-questions.md` → trả lời cổng G3 |
| M0.3 | Chạy office2pdf và Gotenberg trên 10 template, đo thời gian, so với PDF của Word | Ảnh diff + bảng điểm → trả lời G2; danh sách tính năng Word mà template thật dùng → chốt safe subset |
| M0.4 | Spike chuẩn hóa run (Rust, code vứt đi được): tìm `{{...}}` trên 10 template, in vị trí | Báo cáo tag tìm thấy/sai → G1 |
| M0.5 | Chọn tên, kiểm tra crates.io/npm/PyPI/GitHub | Chốt Q1 (G4) |
| M0.6 | Đọc code tham khảo: office2pdf (kiến trúc DOCX→IR→Typst, `World`, font, style/numbering/bảng/section), docx-handlebars (gộp run) | `docs/13-office2pdf-notes.md` + ghi chú gộp run cho S2 |
| M0.7 | Ghi quyết định: ADR cho Q6 (parser viết tay), Q8 (OOXML tự viết) | ADR mới trong `docs/adr/` |

> M0.1 đợt 1 (2026-12-12): đã nhận bộ template mẫu đầu tiên (giữ ngoài repo), bài học ở `15-template-survey.md`. Còn thiếu template soạn trong Word có track changes/field.

**Cổng**: xem `11-feasibility.md` §5. Chỉ bắt đầu v0.1 khi G1 và G3 đạt.

## v0.1 — Dùng được (10–14 tuần)

### S0 — Khởi tạo repo (3–4 ngày)
- `git init`, workspace `Cargo.toml` (edition 2024, pin toolchain bằng `rust-toolchain.toml`), crate rỗng `ooxml`, `core`, `cli`.
- CI (GitHub Actions): `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`, build `wasm32-unknown-unknown` cho `core` (chặn ngay từ đầu việc core lỡ dùng I/O).
- `LICENSE` (Apache-2.0), `README`, `CONTRIBUTING` ngắn, issue template.
- Lệnh thật cập nhật vào `CLAUDE.md`.

**Xong khi**: CI xanh trên repo rỗng, cả build wasm.

### S1 — `ooxml`: đọc/ghi gói an toàn (1 tuần)
- Đọc zip với giới hạn ở `03-architecture.md` §Giới hạn an toàn (kích thước, tỉ lệ nén, số entry, zip slip).
- Mô hình gói: danh sách part (bytes), `[Content_Types].xml`, relationships (`_rels/*.rels`), tra part theo quan hệ (document, header/footer, media).
- Ghi lại zip: `[Content_Types].xml` đầu tiên, part không đụng tới giữ nguyên byte.
- Từ chối XML có `<!DOCTYPE`.
- Nhận diện file OLE2 (`.doc` cũ, DOCX mã hóa) → E006 thay vì lỗi zip khó hiểu.

**Test**: round-trip mọi fixture → zip ra mở lại được, các part giống byte; fuzz target `cargo fuzz` cho đọc zip.

### S2 — Chuẩn hóa run + tìm tag (2 tuần)
- Duyệt `<w:p>` bằng quick-xml streaming, dựng chuỗi phẳng + bảng ánh xạ offset → (run, vị trí).
- Tìm `{{ ... }}` (delimiter cấu hình được, escape `\{{`), gom tag vắt nhiều run vào run đầu, bỏ `proofErr`/`bookmark` giữa tag, không đụng field.
- Áp dụng cho `document.xml`, header, footer.

**Test**: unit test cho từng kiểu tách run (spell-check, rsid, bookmark, định dạng khác nhau giữa tag); các trường hợp docx-handlebars làm sai (`14-docx-handlebars-notes.md` §8: `{` lẻ, `w:delText`, tab/br giữa tag, tag trong field, `{{` không đóng); 4 mẫu hình run khác định dạng ở `15-template-survey.md` §2.2 → kiểm tra W103; XML golden trên fixture; property test: văn bản không chứa tag → output giống hệt input.

### S3 — Parser tag + lỗi có vị trí (1–1,5 tuần)
- Parser viết tay: biến, đường dẫn (`a.b`, `[n]`, `../`, `@root`), `??`, pipe formatter + tham số, `#each`/`#if`/`else if`/`#unless`/`/...`, comment `{{! }}`, ảnh `{{% }}`, chấp nhận smart quote.
- Kiểu `Span`/`Location` (part, đoạn/bảng/hàng/ô, đoạn văn bản xung quanh) dùng chung cho mọi lỗi; mã lỗi E001–E006 theo `04-template-syntax.md` §9.

**Test**: bảng test cú pháp đúng/sai; fuzz target cho parser; snapshot test thông điệp lỗi (`insta`).

### S4 — Scope + IR (2 tuần)
- Ghép tag mở/đóng thành cây khối; xác định scope theo bảng ở `04-template-syntax.md` §3 (inline, đoạn, hàng, nhiều hàng, bảng, `scope=` tường minh); E005 khi scope không hợp lệ.
- Dựng IR: segment tĩnh (bytes) xen node động; đánh dấu đoạn/hàng chỉ chứa tag điều khiển để xóa.
- `CompiledTemplate` serialize được (để cache sau này).

**Test**: fixture cho từng dòng của bảng scope, gồm vòng lặp có tag mở/đóng ở hai hàng riêng và bảng nằm trong content control bị khóa; XML golden.

### S5 — Render: biến, lặp, điều kiện (1,5 tuần)
- Ngữ cảnh dữ liệu (`serde_json::Value`), `@index/@number/@first/@last/@length`, `../`, `@root`, truthy.
- Escape XML, `\n` → `<w:br/>`, `xml:space="preserve"`, chuẩn hóa NFC.
- Sinh lại ID khi nhân bản (`w14:paraId`, `wp:docPr id`, bookmark); mỗi `<w:tc>` còn ít nhất một `<w:p>`.
- Chế độ lenient (W101) / strict.
- `strip_comments`: xóa `comments*.xml`, relationship, content type và mọi `commentRangeStart/End`/`commentReference` trong thân; phát W104 khi template có comment.

**Đầu ra mốc**: **end-to-end đầu tiên** `bloomcast render -t t.docx -d d.json -o out.docx` (CLI tối thiểu làm luôn ở đây). Mở bằng Word/LibreOffice không báo lỗi.

### S6 — Formatter (1 tuần)
- Registry formatter + API đăng ký formatter của host.
- `money`, `number`, `date`, `words:"vi"`, `upper/lower/title`, `trim`, `truncate`, `default`, `checkbox`; locale `vi-VN` mặc định.
- Bảng test riêng cho số → chữ tiếng Việt (0, 10, 15, 21, 101, 1.005, triệu/tỷ, số âm, số lẻ, "lăm/nhăm", "mốt", "linh/lẻ").

### S7 — Ảnh + header/footer (1–1,5 tuần)
- `{{%img}}` đoạn riêng/ô bảng: thêm vào `word/media/`, relationship id mới, `[Content_Types]` cho kiểu ảnh, `<w:drawing>` với kích thước EMU; thay ảnh mẫu qua alt text giữ `wp:extent`.
- Trait `ImageResolver` cho `{"ref": ...}`; core không tải URL.
- Header/footer render với context root.

### S8 — CLI hoàn chỉnh + bộ fixture (1 tuần)
- `bloomcast lint` (mức cơ bản: lỗi cú pháp/scope), `bloomcast render`, đọc data từ file/stdin.
- Bộ fixture theo `08-testing-fidelity.md` cho mọi nhóm case; harness XML golden (chuẩn hóa: bỏ rsid, sắp xếp attribute) + lệnh cập nhật golden có review.

### S9 — Server tối thiểu + Gotenberg (1–1,5 tuần)
- Crate `server` (axum): `POST /v1/render` với template inline (base64/multipart), `output=docx|pdf`, lỗi `422` kèm vị trí; `/healthz`; giới hạn kích thước body; timeout.
- Crate `convert`: trait `Converter`, backend Gotenberg (`reqwest`), `Router` đơn giản (chỉ Gotenberg).
- `docker/compose.yaml`: server + `gotenberg/gotenberg:8` + font Carlito/Caladea/Liberation/Noto.

### S10 — Binding Node + phát hành v0.1 (1,5–2 tuần)
- `bindings/node` bằng napi-rs: `Engine`, `compile`, `render`, `lint` như `07-api.md`.
- CI build prebuilt cho linux-x64/arm64 (gnu + musl), macOS x64/arm64, windows-x64.
- Phát hành: crates.io (`ooxml`, `core`, `cli`), npm, image Docker server; CHANGELOG; trang docs tối thiểu.

**Định nghĩa xong v0.1**: toàn bộ checklist v0.1 ở `09-roadmap.md` + 10 template thật trong M0 render đúng (review tay) + fuzz chạy ≥ 1 giờ không crash.

## v0.2 — Trải nghiệm người soạn (khung)
1. Linter đầy đủ + sinh JSON Schema + validate dữ liệu theo schema. **Đã xong: JSON Schema và kiểm dữ liệu (`docs/04-template-syntax.md` §10; CLI, server, Node), W105 cho track changes, W201 từ backend PDF trong `/v1/lint` của server.**
2. Server: quản lý template có version (`TemplateStore` filesystem), `/lint`, `/schema`, API key, OpenAPI (`utoipa`). **Đã xong (`07-api.md` §Template): kho trong `BLOOMCAST_TEMPLATE_DIR`, cache template đã compile, `GET /openapi.json` viết tay và đối chiếu với các route.**
3. Binding Python (PyO3 + maturin), WASM (wasm-bindgen) + trang demo preview. **Đã xong (`07-api.md` §Python, §WASM); CI test cả hai.**
4. Visual regression: PDF → PNG, so pixel/SSIM; báo cáo fidelity trong CI.
5. **Backend Typst tự viết** (ADR-0006, 6–10 tuần), làm theo thứ tự, mỗi bước có fixture + visual test so với Word và office2pdf:
   - T1: `World` + `FontSet` + trang/lề + đoạn/run cơ bản → PDF đầu tiên. **Đã xong (crate `bloomcast-typst`), kèm T2, T3, T4 (danh sách) và phần lớn T5 (ảnh, header/footer, `PAGE`/`NUMPAGES`, chú thích cuối trang); T6 đã xong (`engine=auto` thử Typst, chuyển sang LibreOffice khi cần); trạng thái ở `06-converters.md`.**
   - T2: style kế thừa (`styles.xml`, docDefaults), căn lề, khoảng cách, line spacing.
   - T3: bảng (độ rộng cột, viền, nền, gộp ô ngang/dọc, header lặp).
   - T4: danh sách (bullet, đánh số đa cấp cơ bản).
   - T5: ảnh inline, header/footer, PAGE/NUMPAGES, ngắt trang.
   - T6: nhận diện tính năng ngoài subset dùng chung với linter (W201), `engine=typst` tường minh.
6. `pagebreak`, lặp nhiều hàng/bảng, strict mode hoàn chỉnh. **Đã xong: `{{pagebreak}}` (`04-template-syntax.md` §6, fixture `page-breaks`) và `scope="section"` (§3, fixture `section-loop`); lặp nhiều hàng, lặp cả bảng và strict mode (E011) đã có từ S5.**

## v0.3 — Đường nhanh ổn định (khung)
1. Router tự chọn backend theo lint report (W201 theo subset đo được của office2pdf).
2. Batch job + webhook (xong: `/v1/jobs`, ADR-0007), cache IR (xong) và cache kết quả.
3. Template con `{{> }}`. **Đã xong (`04-template-syntax.md` §6, fixture `sub-templates`).**

## Thứ tự phụ thuộc
```mermaid
flowchart LR
  M0 --> S0 --> S1 --> S2 --> S3 --> S4 --> S5
  S5 --> S6 & S7 & S8
  S8 --> S9
  S5 --> S10
  S9 & S10 --> R[v0.1]
```
S6, S7, S8 làm song song được nếu có thêm người. S10 (binding) chỉ cần API core ổn định sau S5.

## Việc chạy xuyên suốt
- Mỗi tính năng cú pháp: cập nhật `04-template-syntax.md` + fixture cùng PR.
- Mỗi thay đổi renderer: XML golden (v0.1) / visual test (từ v0.2).
- Nhật ký quyết định: ADR mới cho mọi thay đổi kiến trúc.
- Mỗi thay đổi tài liệu: sửa bản tiếng Anh trước, bản tiếng Việt (`docs/vi/`) trong cùng PR.
- Mỗi sprint: cập nhật checklist ở `09-roadmap.md`.
