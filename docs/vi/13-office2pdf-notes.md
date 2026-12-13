# 13 — Ghi chú đọc code office2pdf

> English (bản gốc): [../13-office2pdf-notes.md](../13-office2pdf-notes.md)

> Đọc ngày 12/12/2026, bản **0.11.1** (mã nguồn từ gói crates.io). Mục đích: học cách làm DOCX → Typst → PDF để tự viết backend `typst` của bloomcast ([ADR-0006](adr/0006-own-typst-backend-reference-office2pdf.md)). Chỉ đọc, không build/chạy.
> Nguồn: <https://github.com/developer0hye/office2pdf> (Apache-2.0). Đường dẫn file dưới đây tính từ `src/` của crate đó.

## 1. Quy mô — điều quan trọng nhất
| Phần | Dòng code (không tính test) | Dòng test |
|---|---|---|
| Parser DOCX (`parser/docx*.rs`) | ~20.100 | ~28.500 |
| Parser XLSX | ~14.000 | ~17.100 |
| Parser PPTX | ~13.500 | ~16.400 |
| Render (sinh Typst, font, PDF — dùng chung) | ~42.600 | ~69.900 |
| IR | ~3.700 | ~1.000 |
| **Tổng crate** | **~105.000** | ~155.000 |

- Làm trong ~10 tháng (0.1.0 ngày 27/02/2026), comment trích dẫn issue tới số **#2300+** → mỗi trường hợp biên của Word là một issue riêng.
- Rất nhiều hằng số được **hiệu chỉnh tay theo bản xuất của Word/LibreOffice** (vd. `JUSTIFIED_SPACING_FLOOR = "80%"`, bù leading 6pt cho textbox, lệch 0,15pt của LibreOffice).
- **Hệ quả cho bloomcast**: muốn bằng office2pdf là không thực tế. Backend tự viết **phải giữ đúng safe subset** và để mọi thứ khác đi Gotenberg. Ước lượng phần subset của bloomcast: khoảng 8–15 nghìn dòng (parser + codegen cho đoạn/run/style/bảng/danh sách/ảnh inline/header-footer). Ước lượng 6–10 tuần là sát, không dư.

## 2. Pipeline (`lib_pipeline.rs::convert_bytes`)
```
bytes ─► phát hiện OLE2 (file mã hóa) → lỗi UnsupportedEncryption
      ─► lấy font nhúng trong file
      ─► Parser (DOCX/PPTX/XLSX) → (ir::Document, Vec<ConvertWarning>)   [bọc catch_unwind]
      ─► dò font thiếu → cảnh báo FallbackUsed
      ─► typst_gen → TypstOutput { source: String (mã Typst), images: Vec<ImageAsset> }
      ─► pdf::compile → typst::compile::<PagedDocument> → typst_pdf::pdf → (PDF, số trang)
      ─► ConvertResult { pdf, warnings, metrics (parse/codegen/compile ms, kích thước, số trang) }
```
Đáng học: **cảnh báo tách khỏi lỗi** (render vẫn ra PDF, kèm danh sách cảnh báo), và **đo thời gian từng pha** ngay trong kết quả.

## 3. IR (`ir/`)
- `Document { metadata, pages: Vec<Page>, styles: StyleSheet }`.
- `Page` có 4 loại: `Flow` (văn bản Word), `FlowContinuous` (section liên tục), `Fixed` (slide PPTX), `Sheet` (XLSX). bloomcast chỉ cần **`Flow`**.
- `FlowPage { size, margins, content: Vec<Block>, header, footer, first_header, first_footer, columns, page_numbering, … }` — mỗi section Word thành một `FlowPage`.
- `Block` là enum: `Paragraph`, `Table`, `List`, `Image`, `PageBreak`, `ColumnBreak`, cùng nhiều loại ngoài subset của bloomcast (`FloatingTable`, `TextFrame`, `FloatingImage`, `FloatingTextBox`, `Chart`, `MathEquation`, `TableOfContents`…).
- `Paragraph { style: ParagraphStyle, runs: Vec<Run> }`, `Run { text, style: TextStyle, href, footnote, inline_box }`.
- **Style được resolve hết lúc parse**: IR không giữ chuỗi kế thừa style. Mỗi paragraph/run mang style đã gộp (docDefaults → style `basedOn` → style trực tiếp). Codegen không phải hiểu cascade của Word.
- `Table { rows, column_widths, header_row_count, … }`, `TableCell { content: Vec<Block>, col_span, row_span, border, background, … }`. Có `row_span` trong IR (README nói rowspan chỉ cảnh báo trong vài trường hợp — cần thử thực tế).
- Field PAGE/NUMPAGES được mã hóa thành **ký tự sentinel** trong text (`U+0011`, `U+0012`), codegen thay bằng `counter(page)`. Mẹo gọn, dễ áp dụng.

## 4. Parser DOCX (`parser/docx.rs` + ~40 file `docx_context_*`)
- Dùng **`docx-rs` (bản fork riêng của họ)** để đọc mô hình chính, cộng **hàng chục lượt quét XML thô bằng quick-xml** cho những gì docx-rs không có: cột, viền trang, đánh số trang, line numbering, căn dọc section, kerning, ligature, theme font, ngôn ngữ mặc định, khung (`framePr`), wrap…
  → **Bài học cho Q8**: mô hình cấp cao (docx-rs) không đủ, cuối cùng vẫn phải đọc XML thô → củng cố quyết định bloomcast **tự viết lớp `ooxml` trên quick-xml** và dùng chung cho core/linter/converter.
- Thứ tự: mở rộng altChunk → đọc settings (tab mặc định, compat mode, auto-hyphenation) → quét trước các asset → `docx_rs::read_docx` → numbering → map ảnh/hyperlink → **style map** → numbering map → header/footer → duyệt `document.children`, mỗi phần tử bọc `catch_unwind`.
- Style cascade (`docx_styles.rs`): `build_style_map` dựng chuỗi `basedOn`, `merge_paragraph_style` / `merge_text_style` gộp style tường minh với style đã resolve; xử lý trường hợp không có `styles.xml` bằng **mặc định dựng sẵn của Word**.
- Danh sách (`docx_lists.rs`): `build_numbering_map` + `group_into_lists` gom đoạn có `numPr` liên tiếp thành `Block::List`.
- Bảng (`docx_tables.rs`): `convert_table`, giới hạn lồng `MAX_TABLE_DEPTH = 64`.
- Phòng thủ: giới hạn độ sâu, `catch_unwind` quanh từng phần tử, lỗi một phần → cảnh báo `ParseSkipped` thay vì hỏng cả file.

## 5. Sinh mã Typst (`render/typst_gen*.rs`)
- Sinh **mã Typst dạng chuỗi** (`String`), ảnh đưa kèm dưới dạng file ảo. Ước lượng ~2 KB mã/trang.
- Trang: `#set page(width:…pt, height:…pt, margin: (…))`, header/footer qua `#set page(header: …, footer: …)`.
- Bảng: `#table(...)` với `table.header(repeat: true, …)` cho hàng tiêu đề lặp; hàng tiêu đề không lặp dùng `repeat: false`.
- **Escape text trong markup là nguồn lỗi lớn** (`typst_gen_text.rs::escape_typst`), mỗi quy tắc gắn với một issue:
  - Chuẩn hóa **NFC** trước khi escape (khớp với yêu cầu tiếng Việt của bloomcast).
  - Escape `# * _ \` < > @ \ ~ / $ [ ] { } " ' -` (quote và `-` vì Typst tự đổi thành smart quote / en dash / dấu trừ).
  - Đầu dòng: `-`, `+`, `=` bị hiểu thành list/heading; `"2026. "` bị hiểu thành danh sách đánh số → phải escape dấu chấm.
  - `\n` → `#linebreak();` (dấu `;` để ký tự sau không bị nối thành lời gọi hàm).
  - Nhiều dấu cách liên tiếp bị markup gộp → xuất dạng chuỗi code `#"   ";`.
- **Bài học cho bloomcast**: thay vì escape markup, cân nhắc đưa **mọi text người dùng vào dạng chuỗi code-mode** (`#"..."` hoặc `#text(...)[#"..."]`) — chỉ cần escape `\` và `"`, tránh hẳn cả lớp lỗi ở trên. Cần đo xem có ảnh hưởng ngắt dòng/kerning giữa các run không (spike T1).

## 6. World và compile (`render/pdf.rs`)
- `MinimalWorld` implement `typst::World`:
  - `main()` = một file ảo `main.typ`; `source()`/`file()` chỉ trả mã nguồn và ảnh trong `HashMap<String, Bytes>`, mọi đường dẫn khác → `NotFound` (**không đọc đĩa** — đúng yêu cầu an toàn của bloomcast).
  - `font()` có cache theo index; ưu tiên bảng `kern` cũ để khớp cách Office đặt chữ.
  - `today()` trả `None` → output tất định.
- Compile: `typst::compile::<PagedDocument>(&world)` → `typst_pdf::pdf(&doc, &PdfOptions { standards, timestamp, tagged, .. })`. PDF/A-2b qua `typst_pdf::PdfStandard::A_2b`, PDF/UA qua `Ua_1`.
- **Cache comemo**: `TypstCompilationGuard` gọi `comemo::evict(0)` khi bắt đầu một nhóm compile để bộ nhớ không phình theo thời gian — **bắt buộc phải có trên server chạy lâu**.
- Phiên bản: `typst`, `typst-pdf`, `typst-layout`, `typst-kit` cùng **0.15** (từ 0.15 `PagedDocument` không còn re-export qua `typst`, phải thêm `typst-layout`).

## 7. Font (`render/font_subst.rs`, `font_context.rs`, `fonts/`)
- Native: quét **font hệ thống** (cache toàn tiến trình) + đường dẫn người dùng thêm. WASM: chỉ font nhúng.
- Bảng thay thế theo lớp (serif/sans): `Calibri → Carlito → Liberation Sans`, `Times New Roman ↔ Liberation Serif/Tinos`, `Arial ↔ Liberation Sans/Arimo`…; phát cảnh báo `FallbackUsed { from, to }`.
- Font đóng gói kèm (~4,8 MB): Noto Sans/Serif, Noto Sans CJK SC, Selawik (thay Segoe UI), có file giấy phép OFL.
- **bloomcast làm khác**: server **không** quét font hệ thống; chỉ dùng `FontSet` tường minh (tất định, giống nhau trên mọi máy). Có thể lấy ý tưởng bảng thay thế và cảnh báo fallback. Cần thêm font có đủ dấu tiếng Việt (Noto đã đủ).

## 8. Kiểm thử
- Test unit rất dày, phần lớn **khẳng định chuỗi mã Typst sinh ra** (vd. `typst_gen_table_codegen_tests.rs`) và cấu trúc IR sau parse (`tests/docx_fixtures.rs`).
- Có `pdf_validation`, `perf_validation`, `public_visual_audit`, `bulk_conversion`; fixture không nằm trong gói crates.io (phải lấy từ GitHub nếu cần).
- **Bài học**: test ở 3 tầng — IR sau parse, mã Typst sinh ra (snapshot), PDF/ảnh — để biết lỗi nằm ở tầng nào.

## 9. Áp vào kế hoạch T1–T6 của bloomcast
| Bước (12-development-plan.md, v0.2) | Đọc kỹ trong office2pdf | bloomcast làm khác |
|---|---|---|
| T1 World + trang + đoạn/run | `render/pdf.rs` (MinimalWorld, guard comemo), `typst_gen.rs::write_page_setup`, `typst_gen_text.rs` | Font chỉ từ `FontSet`; text người dùng dạng chuỗi code-mode |
| T2 Style kế thừa | `parser/docx_styles.rs` (`build_style_map`, `merge_*`), `word_built_in_doc_defaults` | Đọc `styles.xml` bằng crate `ooxml`; resolve hết lúc parse như họ |
| T3 Bảng | `parser/docx_tables.rs`, `render/typst_gen_tables.rs` (header lặp, span, viền) | Thử ngay gộp ô dọc trên template thật |
| T4 Danh sách | `parser/docx_lists.rs`, `numbering.rs`, `render/typst_gen_lists.rs` | Chỉ bullet + đánh số đa cấp cơ bản |
| T5 Ảnh, header/footer, PAGE/NUMPAGES | `docx_media.rs`, `docx_sections.rs`, sentinel `U+0011/U+0012` | Chỉ ảnh inline, header/footer mặc định + trang đầu |
| T6 Nhận diện ngoài subset | Cách họ phát `ParseSkipped`/cảnh báo | Dùng chung bộ nhận diện với linter (W201) |

## 10. Tóm tắt quyết định rút ra
1. Giữ **IR đã resolve style**, chỉ loại `Flow`, chỉ các `Block` trong subset.
2. **Lớp `ooxml` tự viết** là đúng (họ dùng docx-rs nhưng vẫn phải quét XML thô rất nhiều).
3. Text người dùng → **chuỗi code-mode** trong Typst (thử ở T1), giữ NFC.
4. World **không đọc đĩa**, `today() = None`, **evict comemo** định kỳ.
5. Cảnh báo tách khỏi lỗi; `catch_unwind` quanh từng phần tử; giới hạn độ sâu.
6. Pin `typst`/`typst-pdf`/`typst-layout` cùng phiên bản (0.15 tại thời điểm đọc).
7. Không theo đuổi độ phủ của office2pdf; mọi thứ ngoài subset → Gotenberg.

## 11. Bài học khi xây bloomcast-typst (12/2026)
1. Word **gộp** khoảng cách ở ranh giới hai đoạn thành giá trị lớn hơn giữa `w:after` của đoạn trên và `w:before` của đoạn dưới, không cộng lại (office2pdf đo trên Word, LibreOffice cho kết quả giống trên các mẫu của chúng ta).
2. Hộp dòng: chân chữ nằm cách đỉnh dòng `ascent + line gap`; giãn dòng `w:lineRule="auto"` hệ số lớn hơn 1 thêm phần dư **phía dưới** dòng, nhỏ hơn 1 thì co cả hộp; dòng cố định (exact) chia phần dư lên trên và xuống dưới. Đặt toàn bộ chiều cao dòng vào hộp dòng (`top-edge`/`bottom-edge`), không dùng `leading` vì Typst chỉ thêm leading giữa các dòng.
3. Từ Typst 0.13, chữ đứng một mình trong một block **không phải đoạn văn**: `first-line-indent`/`hanging-indent` đặt trên `par` không có tác dụng nếu không bọc nội dung trong `par[...]` tường minh.
4. `v` weak ở đầu một khối bị bỏ: `w:before` của đoạn đầu tiên trong ô bảng phải ghi thành khoảng cố định.
5. PDF/A cần ngày tạo tài liệu: truyền thời điểm tạo vào, World vẫn không có đồng hồ.
6. Đoạn trong chú thích cuối trang ghi dưới dạng run: một block trong `footnote[...]` đẩy số chú thích xuống dòng riêng.
7. Viền và nền đoạn văn thuộc về một khối bên trong phần đệm thụt lề: `outset` của Typst mở rộng vùng được vẽ (phần lấn 1,44pt của Word, `w:space` của viền hai bên) mà không dịch chữ, còn inset trên/dưới giữ `space + width/2` vì Typst đặt nét viền ở giữa mép khối. Các đoạn cùng viền tạo thành một khung; khoảng trống giữa chúng phải nằm trong khối phía trên chứ không phải spacing, nếu không nền sẽ bị đứt.
8. `w:widowControl`: văn bản do công cụ khác tạo thường ghi `w:val="0"`, trong khi Typst mặc định tránh dòng lẻ, nên với các đoạn đó phải tắt cơ chế của Typst (`text.costs` widow/orphan 0%), nếu không trang sẽ ngắt sớm một dòng. Còn khi không đâu trong chuỗi style khai báo nó, Word 2016 và LibreOffice đều vẫn bật (đã đo: một đoạn không có phần tử này bị chuyển cả sang trang sau thay vì để dòng đầu nằm cuối trang); bản trước của ghi chú này coi trường hợp đó là tắt.
9. Từ rộng hơn ô bảng: Word đưa từ đó xuống dòng mới rồi bẻ ở mép dòng. Chèn khoảng trắng rộng 0 giữa các chữ cái thì Typst kéo phần đầu của từ lên dòng trước, và các ký tự đó còn nằm trong lớp chữ của PDF (tìm kiếm, copy bị hỏng); thay vào đó tự tính điểm ngắt từ độ rộng ký tự của font và ghi ngắt dòng bắt buộc (U+2028) trước từ và tại mỗi điểm cắt, không để lại ký tự nào. `tblCellMar` từ table style và `tcMar` của từng ô làm bề rộng bên trong đổi đủ để dịch các điểm ngắt này.
10. Tab stop cần đo: Typst không có tab stop, còn `h(1fr)` chỉ đủ cho một mốc phải ở lề. Đo phần chữ trước mỗi tab trong một `context` rồi tiến tới mốc đầu tiên vượt quá vị trí hiện tại thì mốc giữa, mốc phải, ký tự dẫn (`box(width:, repeat(...))`) và mốc mặc định đều đặt đúng như Word. Mốc tính từ lề, nên vị trí bắt đầu là thụt dòng đầu; mốc của đoạn có `w:val="clear"` xoá mốc của style ở cùng vị trí, nên phải gộp mốc chứ không ghi đè cả danh sách.
11. Typst không có chữ bao quanh ảnh, nhưng có thể tìm chỗ tách bằng cách đo: dàn các đoạn trong cột hẹp cạnh ảnh rồi tìm nhị phân từ cuối cùng mà dòng chứa nó vẫn bắt đầu trên đáy ảnh (`measure(...).height - chiều cao dòng < đáy`). Phần đầu kết thúc bằng `linebreak(justify: true)` để dòng cuối vẫn căn đều, phần còn lại chạy hết bề rộng, không thụt dòng đầu, không nhãn. Đoạn có tab không tách, vì phần dàn tab đo cả đoạn. Kiểu bao chữ không dàn được phải bị từ chối ở chế độ strict dù chỉ phát hiện lúc sinh mã, nếu không `engine=auto` sẽ giữ lại ảnh vẽ đè lên chữ.
12. Frame dùng lại cách dàn chữ bao quanh ảnh: frame có chữ chạy cạnh là một "ảnh" mà Typst tự đo kích thước (`auto` cho bề rộng giữ chỗ và đáy), còn drop cap là frame có chữ hoa đặt `top-edge: "cap-height"` và `bottom-edge: "baseline"`, nên chân chữ rơi đúng đường chân của dòng cuối nó trải qua. Frame neo theo văn bản được đặt từ đoạn sau nó, và frame chỉ khai báo kiểu bao chữ thì không đặt gì (Word cho nó chảy như đoạn thường). Frame `notBeside` đứng giữa các đoạn nên khoảng cách phía trên đặt trước nó; frame đè và chữ hoa ở lề không chiếm chỗ nên khoảng cách chuyển sang đoạn sau.
13. Vị trí bút chỉ cộng dồn bề rộng sẽ sai ngay khi một phần chữ xuống dòng. Điểm kết thúc trên dòng cuối đo được: dàn phần chữ đó sau `h(pen)` trong một khối rộng bằng dòng, rồi tìm nhị phân `box` rộng nhất còn vừa phía sau mà không thêm dòng; vị trí bút là cuối dòng trừ bề rộng đó. Chỉ phần chữ bị xuống dòng mới tốn công tìm.
14. Từ rộng hơn dòng không chỉ là chuyện trong ô bảng: một chuỗi dấu chấm hay gạch dưới làm dòng để điền tay cũng là một "từ", và ngoài ô bảng Typst để nó tràn khỏi trang, mất phần vượt lề. Phải bẻ từ quá dài theo bề rộng cột ở mọi chỗ, không riêng trong ô. So số ký tự với PDF của Word (chứ không chỉ số trang) mới phát hiện ra lỗi này.
15. Khớp chỗ ngắt trang của Word là tổng của nhiều quy tắc dọc nhỏ, mỗi cái chưa tới một dòng nhưng cộng lại thành một dòng ở cuối trang: đo độ lệch dọc từng dòng so với PDF của Word và tìm chỗ độ lệch *nhảy bậc*, đừng nhìn tổng. Các bậc tìm thấy: đoạn rỗng lấy cỡ chữ của run rỗng, viền nửa point, dấu cách cuối đoạn làm xuống dòng cả một dòng, chiều cao đường phân cách chú thích, và footer cao hơn lề.
16. EMF/WMF: office2pdf chỉ chuyển đường nét EMF (không chữ, không bitmap, không WMF) trong phần đọc PPTX. bloomcast dùng được một crate, nhưng chỉ sau khi thử các ứng viên trên metafile thật *và* metafile bị làm hỏng: một ứng viên panic với dữ liệu hỏng, một ứng viên khác từ chối file hợp lệ. Bộ đọc dữ liệu không tin cậy phải được thử bằng vòng đột biến nhanh trước khi dùng, và phải ghim phiên bản.
17. Có giới hạn chỉ lộ ra sau khi dàn trang (ở đây: lưới thay cho cột không đều có tràn sang trang sau không). Thay vì đoán trước khi dàn, ghi một `metadata` có nhãn từ khối `context` khi vượt giới hạn rồi truy vấn nhãn đó trên tài liệu đã dàn; strict mode vẫn từ chối và chuyển sang LibreOffice được.
18. Typst không có cân cột, nhưng `measure(width:, height:, block(columns(n, body)))` cho biết chữ có vừa không: nó trả về cột cao nhất, hoặc đúng chiều cao đã cho khi chữ tràn. Chia đôi theo chiều cao đó tìm được chiều cao cân cột của Word trong khoảng chục lần đo, tất cả trong một khối `context`, không phải biên dịch lại.
19. Đoạn chỉ chứa một dấu ngắt trang (`<w:p><w:r><w:br w:type="page"/></w:r></w:p>`), hoặc kết thúc bằng nó, **không** chiếm dòng nào ở trang sau trong Word 2016 (chế độ tương thích 15): đo từng dòng so với PDF xuất từ Word, trang sau bắt đầu ở cùng độ cao như mọi trang khác; LibreOffice cũng vậy. Ghi chú trước đây ở mục này nói ngược lại; backend Typst đã giữ một dòng trống và đẩy cả trang xuống khoảng một dòng. Hãy chốt những quy tắc kiểu này bằng cách đo vị trí chữ trong PDF của Word (`bloomcast-fidelity` chỉ ra trang kém nhất), đừng nhìn bằng mắt.
20. Typst chỉ áp `first-line-indent` cho chữ căn đầu dòng. Word căn giữa (hoặc căn phải) dòng đầu trong phần bề rộng còn lại sau khoảng thụt, và template thật dùng cách này để đặt khối ngày tháng hay chữ ký ở nửa phải trang: hãy xuất khoảng thụt thành một `#h()` cố định ở đầu đoạn.
21. Bảng rộng hơn cột với `w:jc` căn phải (hoặc giữa) trong Word sẽ tràn qua lề trái, mép phải (hoặc tâm) vẫn ở đúng chỗ. `align` của Typst giữ khối bị tràn ở đầu dòng, nên phải tự tính độ lệch trái từ lưới cột và bề rộng cột, âm nếu cần.
22. `w:trHeight` (quy tắc mặc định `atLeast`) tính cả lề ô. Hàng của Typst không có chiều cao tối thiểu (đặt cố định thì bị cắt), nhưng một ô chứa `grid(columns: (0pt, 1fr), box(height: h), body)` giữ hàng cao ít nhất `h`, chữ căn bên cạnh.
23. Word ngắt dòng tham lam, từng dòng một. Mặc định của Typst với chữ căn đều cân nhắc mọi điểm ngắt của cả đoạn cùng lúc (và có thể bóp khoảng trắng), nên dòng ra khác; `par(linebreaks: "simple")` khớp Word hơn (đã đo từng dòng).
24. Unicode cho phép ngắt sau `/`, Word thì không: nó giữ nguyên `và/hoặc` hay `1/2`. Hãy gói những từ đó trong `box[...]` thay vì chèn ký tự nối từ, vì ký tự đó sẽ lọt vào chữ khi copy hay tìm kiếm.
25. Typst cho dòng không có chữ chiều cao bằng 0, và bỏ dòng cuối của đoạn nếu dòng đó chỉ có khoảng trắng. Hệ quả: hộp dùng để đo phải chứa một ký tự (`box(width: w)[\u{200B}]`), nếu không sẽ không thấy được việc nó làm tràn dòng; và một loạt Tab tràn sang dòng mới cần một ký tự rộng 0 đi kèm mỗi Tab để giữ dòng cuối.
26. Đo vị trí theo chân chữ, đừng theo đỉnh chữ: `pdftotext -bbox` lấy `yMin` từ độ cao khai báo của font, mà font của Word và font thay thế tương thích số đo lại khai báo khác nhau.
