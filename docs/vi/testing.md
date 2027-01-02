# Kiểm thử và độ trung thực

Mục tiêu: **file sau khi điền trông như người soạn gõ tay vào template; PDF trông như khi mở bằng Word.**

## Bộ fixture
```
fixtures/<tên-case>/
├─ template.docx
├─ data.json
├─ expected.docx         (golden, sinh lần đầu rồi review tay)
├─ reference-word.pdf    (in từ Microsoft Word — chuẩn so sánh PDF)
└─ meta.toml             (mô tả, tính năng dùng, ngưỡng sai khác)
```
Cách bố trí và công cụ hiện tại:
- Fixture viết từ đầu với dữ liệu bịa. `src/document.xml` (cùng `src/header1.xml`, `src/footer1.xml`, `src/comments.xml`, `src/numbering.xml` nếu có, và ảnh trong `src/media/` được liên kết là `rIdMedia1`…) là nguồn dễ đọc; `cargo run -p bloomcast-core --example build_fixture -- fixtures/<case>` đóng gói thành `template.docx`.
- `meta.toml` có `description` và `features` (có test kiểm tra) và đặt tùy chọn engine: `strict = true|false`, `strip_comments = true|false`. Fixture phải render không có cảnh báo.
- `cargo test -p bloomcast-core --test fixtures` render mọi case, kiểm tra output ổn định (render hai lần ra cùng bytes), XML hợp lệ, không còn tag, và so từng part với `expected.docx`: part XML được **chuẩn hóa** (bỏ thuộc tính `rsid*`, sắp xếp thuộc tính), part khác so theo từng byte. Khi sai, liệt kê từng case, từng part kèm chỗ khác đầu tiên.
- Cập nhật golden: `UPDATE_GOLDEN=1 cargo test -p bloomcast-core --test fixtures` chỉ ghi lại các case có output thay đổi và in tên chúng (`updated golden: <case> (<part> differs …)`); xem `git diff --stat fixtures/` và các part được liệt kê trước khi commit.
- Các case hiện có: `invoice-basic` (biến, tag tách run, lặp dòng/đoạn, header/footer), `nested-loops-conditions`, `repeated-ids-empty-loops`, `comments-stripped`, `formatters-vi`, `images` (tag trong văn bản, header, vòng lặp, thay ảnh qua alt text), `table-loops-merged-cells` (mỗi mục hai dòng, vMerge/gridSpan, điều kiện theo dòng, bảng trong vòng lặp đoạn), `lists-vietnamese-text` (danh sách đánh số + gạch đầu dòng lồng nhau, NFD → NFC, tag tách run có rsid/proofErr, footer có field), `large-table` (1000 dòng), `page-breaks` (`{{pagebreak}}` mở đầu mỗi thư trong vòng lặp, và giữa đoạn), `section-loop` (`scope="section"` lặp một section trang ngang; điều kiện bị ẩn vẫn giữ dấu ngắt section ở đoạn đánh dấu), `rich-text` (`{{~…}}` trong câu, đứng một mình trong đoạn, theo từng mục vòng lặp và trong ô bảng: định dạng, link, danh sách lồng, tiêu đề, bảng trong ô), `qr-barcode` (QR có độ rộng và mức H, Code 128 có chiều cao, mã vạch theo từng hàng của vòng lặp bảng), `arithmetic` (thành tiền có chiết khấu dự phòng, hàm gộp, VAT và tổng cộng với `money`/`words`, điều kiện theo tổng tính được), `spreadsheet-report` (template XLSX viết tay trong `src/package/`: lặp theo hàng với số có kiểu và công thức mỗi hàng, `SUM` giãn theo vòng lặp, ô gộp, định dạng có điều kiện, vùng in và defined name trên tên sheet có ngoặc), `presentation-slides` (template PPTX viết tay: tag tách qua hai run, slide lặp theo phần tử với bảng lặp dòng và ảnh thay qua alt text trên mỗi bản sao, slide giữ và xóa theo điều kiện).
- Chưa có `reference-word.pdf` (CI không có Word): tầng ảnh (§Báo cáo fidelity) dùng nó khi có, không thì so Typst với LibreOffice.
Nhóm case: biến, run bị tách, lặp inline/đoạn/hàng/bảng, lặp lồng, if/else, formatter VN, ảnh, header/footer, bảng gộp ô, danh sách đánh số, tiếng Việt có dấu, file lớn (1000+ hàng).

## Các tầng test
| Tầng | Kiểm tra |
|---|---|
| Unit | Parser, biểu thức, formatter (số→chữ tiếng Việt có bảng test riêng) |
| XML golden | So `document.xml` đã chuẩn hóa (bỏ rsid, sắp xếp attribute) với golden |
| Hợp lệ | Mở lại bằng parser OOXML; validate theo schema OOXML; (CI tùy chọn) mở bằng LibreOffice headless không lỗi |
| Ảnh (visual) | PDF → raster hóa từng trang trong tiến trình → điểm layout (SSIM mật độ mực), SSIM điểm ảnh và tỉ lệ mực khác so với `reference-word.pdf`; ngưỡng theo case (`bloomcast-fidelity`, §Báo cáo fidelity) |
| Fuzz | `cargo fuzz` cho parser tag, đọc zip/XML và chuyển EMF/WMF (đầu vào không tin cậy); `docker/fuzz.sh` chạy mọi target trong container (không cần rustup) |
| Property | Render với dữ liệu ngẫu nhiên theo schema → luôn ra file hợp lệ |
| Tất định | Render hai lần cùng đầu vào → output giống từng byte (ID, thứ tự entry zip, timestamp) |

## Báo cáo fidelity
`crates/fidelity` (`bloomcast-fidelity`) raster hóa PDF ngay trong tiến trình bằng hayro (thuần Rust, đúng phiên bản Typst đang dùng: không cần poppler hay công cụ hệ thống nào) và chấm điểm một PDF so với PDF tham chiếu theo từng trang, **chỉ trên phần mực** (điểm ảnh tối hơn 200), vì giấy trắng sẽ khiến hai trang bất kỳ trông giống nhau:
- **layout**: SSIM của mật độ mực trong các ô khoảng 3 mm. Cùng dòng, cùng bảng, cùng chỗ ngắt ở cùng vị trí thì điểm cao dù khác font; dòng bị dời, khối đặt sai chỗ hoặc ngắt trang ở chỗ khác thì điểm thấp. Ngưỡng dùng điểm này.
- **ssim**: SSIM mức điểm ảnh trên các khối 8×8 có mực (khác font là điểm thấp).
- **ink differing**: tỉ lệ điểm ảnh có mực bị khác.
- Trang thiếu ở một bên được 0 điểm, nên lệch một trang là thấy ngay.

Lệnh (mặc định 50 dpi):
- `cargo run --release -p bloomcast-fidelity -- compare reference.pdf candidate.pdf [--diffs DIR]` — hai PDF bất kỳ, ví dụ PDF xuất từ Word của một template riêng (để ngoài repo) so với PDF của Bloomcast. Ảnh diff: xám = có mực ở cả hai, đỏ = chỉ có ở bản tham chiếu (thiếu), xanh = chỉ có ở bản được chấm (thừa).
- `cargo run --release -p bloomcast-fidelity -- report --fonts DIR [--gotenberg http://localhost:3000] [--out target/fidelity] [--check]` — chuyển `expected.docx` của mọi fixture bằng Typst (strict, không được thì best effort kèm ghi chú) và LibreOffice, chấm mỗi bản so với `reference-word.pdf` nếu fixture có, không thì chấm Typst so với LibreOffice; ghi `report.md`, `report.json`, các PDF và ảnh diff. `--check` báo lỗi khi một backend có điểm dưới `visual_min_layout = 0.85` (trong `meta.toml`) so với bản Word.

Kết quả đầu tiên (12/2026):
- Fixture, Typst so với LibreOffice: layout 0,06–0,75. Hai backend vẽ cùng nội dung và cấu trúc bảng; phần lớn chênh lệch là do fixture không có `styles.xml`, nên mỗi backend tự chọn font và giãn dòng mặc định, các dòng trôi dần xuống cuối trang. Chỉ PDF từ Word mới phân xử được mặc định nào đúng — bước tiếp theo là có `reference-word.pdf` cho từng fixture.
- Ba template thật so với PDF xuất từ Word 2016: số trang khớp ở cả hai backend; layout LibreOffice 0,68–0,72, Typst 0,55–0,66. Các trang kém nhất chỉ ra lỗi cụ thể của Typst: khối ngày tháng và chữ ký căn giữa sau một khoảng thụt dòng đầu lớn (Typst bỏ qua khoảng thụt với chữ căn giữa), và một dòng trống được giữ sau ngắt trang mà Word không dành chỗ. Tiếp đó là bảng căn phải rộng hơn lề, chiều cao tối thiểu của hàng, và chống dòng lẻ khi không khai báo. Rồi đến ngắt dòng: Word lấp đầy từng dòng một và giữ nguyên cụm `a/b`, và vị trí bút sau chữ tràn dòng trước một Tab bị đo sai. Sau khi sửa, mọi trang chứa đúng những chữ như bản Word, chân dòng lệch Word trong 2–3 pt ở mọi trang trừ một, Typst đạt 0,67–0,75 (LibreOffice 0,68–0,72) và trang kém nhất từ 0,01 lên 0,51; đếm ký tự từng dòng thì Typst khớp Word 305/319 dòng, LibreOffice 299. Hãy so vị trí dòng theo chân chữ (`yMax`), đừng theo đỉnh chữ: font của Word và font thay thế khai báo độ cao khác nhau, trông như lệch 3 pt mà thật ra không có.
- So với office2pdf 0.11.1 (chạy một lần ngoài repo, 12/2026, cùng thư mục font; nó còn đọc font hệ thống của macOS, có lợi cho nó): trên cùng ba template so với Word, bố cục office2pdf 0,27–0,57, backend Typst của Bloomcast 0,67–0,75, LibreOffice 0,68–0,72; đếm ký tự từng dòng khớp Word 283/319 dòng (Typst 305, LibreOffice 299). Số trang khớp cả ba. Chỗ office2pdf lệch là hàng bảng nhảy sang trang khác và khối chữ ký xếp khác. Cả 13 fixture đều chuyển được bằng cả ba backend, và backend của Bloomcast ở chế độ strict (không phải quay về); fixture chưa có PDF Word nên chưa chấm điểm. Thời gian mỗi tài liệu (font đã nạp): Typst của Bloomcast 15–50 ms, office2pdf 0,2–0,6 s (mỗi lần chạy ở đây gồm cả việc nạp font).
- `large-table`: Typst 17 trang, LibreOffice 21 (lại do chiều cao dòng).

Báo cáo chưa chạy trong CI: cần Gotenberg và bản tham chiếu từ Word mới có ý nghĩa. Thư viện và CLI được test trong `cargo test` (font từ `typst-assets`).

Mục tiêu: CI xuất bảng này (case × backend → điểm, ảnh diff) và docs site công bố, để người dùng biết rõ tính năng nào render chuẩn đến đâu.

## Benchmark

Benchmark `criterion` trên các golden fixture:

```bash
cargo bench -p bloomcast-core --bench render       # compile và render, theo từng fixture
cargo bench -p bloomcast-typst --bench pdf         # DOCX đã render → PDF qua Typst
cargo bench -p bloomcast-core --bench render -- --save-baseline main   # trước khi sửa
cargo bench -p bloomcast-core --bench render -- --baseline main        # sau khi sửa
```

CI chỉ build chúng (`cargo clippy --all-targets`): máy chạy CI dùng chung dao động quá nhiều để thời gian chặn được merge, nên hãy so với baseline đã lưu trên cùng một máy trước khi merge thay đổi ở renderer hoặc backend Typst.

Đo ngày 2026-12-17 (engine trên Apple M1 Pro; server build từ mã nguồn, chạy trong máy ảo podman 4 CPU, 6 GB, Gotenberg chạy cạnh như `docker/compose.libreoffice.yaml`; `ab` với 8 request cùng lúc, lặp cùng một request trong 20 s, hoặc 40 s khi qua LibreOffice; không request nào lỗi; compile và render đo ngày 2026-12-13):

| Việc | Tài liệu nhỏ một trang | Bảng 1.000 dòng |
|---|---|---|
| compile | 0,3 ms | 0,15 ms |
| render (template đã compile) | 0,18 ms | 7,8 ms |
| Typst → PDF, trong tiến trình | 4,6 ms | 199 ms |
| Server, xuất DOCX | ~870–1.020 req/s, p50 3 ms | ~250 req/s, p50 31 ms |
| Server, PDF qua Typst | ~560 req/s, p50 13 ms | ~18 req/s, p50 390 ms |
| Server, PDF qua LibreOffice | ~26 req/s, p50 235 ms | ~1,6 req/s, p50 4,8 s |

PDF của mọi định dạng, cùng lần đo. "Trong tiến trình" là `topdf --repeat 20` trên file đã render (font đã nạp sẵn); các file biểu đồ là file mẫu tạo bằng python-pptx và XlsxWriter, không nằm trong repo.

| Đầu vào | Typst, trong tiến trình | Server qua Typst (req/s, p50, p95) | Server qua LibreOffice (req/s, p50, p95) | Typst nhanh hơn |
|---|---|---|---|---|
| Hoá đơn, DOCX, 1 trang (`invoice-basic`) | 4,6 ms | 561, 13 ms, 22 ms | 26,2, 235 ms, 632 ms | ×21 |
| Bảng 1.000 dòng, DOCX, 17 trang (`large-table`) | 199 ms | 18,4, 390 ms, 590 ms | 1,6, 4,8 s, 5,3 s | ×11 |
| Báo cáo, XLSX, 1 trang (`spreadsheet-report`) | 2,8 ms | 532, 14 ms, 21 ms | 23,3, 287 ms, 625 ms | ×23 |
| Slide, PPTX, 5 slide (`presentation-slides`) | 2,9 ms | 442, 17 ms, 25 ms | 17,9, 381 ms, 752 ms | ×25 |
| 3 biểu đồ trong DOCX, 2 trang | 3,0 ms | 485, 15 ms, 25 ms | 6,1, 1,2 s, 1,7 s | ×79 |
| 3 biểu đồ trên trang tính, XLSX, 2 trang | 6,0 ms | 772, 9 ms, 14 ms | 10,8, 594 ms, 2,0 s | ×72 |
| 8 biểu đồ, PPTX, 8 slide | 7,8 ms | 267, 29 ms, 40 ms | 3,6, 2,1 s, 2,7 s | ×74 |

Qua Typst, server bị giới hạn bởi số CPU (mỗi CPU một lần chuyển); LibreOffice chỉ chuyển từng file một trên mỗi instance Gotenberg và chậm nhất với biểu đồ.

**Đo từ macOS.** Trên Mac, `ab` gọi `localhost:8080` phải đi qua phần chuyển cổng của podman (gvproxy), làm giảm throughput và có lúc treo: vài request mất 1–13 s và bị reset kết nối khi quá ~64 kết nối, những điều không xảy ra bên trong máy ảo. Các số ở trên đo theo cách đó nên thấp hơn khả năng thật của server; muốn đo đúng server, chạy `ab` từ một container cùng mạng (`podman run --rm --network <net> -v $PWD/bench:/b httpd:2.4-alpine ab …`).

**Bộ cấp phát bộ nhớ và RAM** (2026-12-18, cùng máy ảo, `ab` chạy trong mạng podman, alpha.5 dùng bộ cấp phát của glibc so với `main` dùng mimalloc; mỗi bài chạy một lần nên chênh vài phần trăm là nhiễu):

| Việc | glibc (0.1.0-alpha.5) | mimalloc | mimalloc, `MIMALLOC_PURGE_DELAY=0` |
|---|---|---|---|
| Hóa đơn → DOCX, 64 client | 6.180 req/s | 6.400 req/s | 7.020 req/s |
| Hóa đơn → PDF (Typst), 16 client | 1.120 req/s, p50 14 ms | 1.230 req/s, p50 13 ms | 1.230 req/s, p50 13 ms |
| XLSX → PDF (Typst), 16 client | 909 req/s | 1.030 req/s | 757 req/s |
| PPTX → PDF (Typst), 16 client | 722 req/s | 834 req/s | 797 req/s |
| Bảng 1.000 dòng → DOCX, 16 client | 388 req/s | 472 req/s | 383 req/s |
| Bảng 1.000 dòng → PDF (Typst), 4 client | 19,7 req/s, p50 172 ms | 26,6 req/s, p50 133 ms | 21,1 req/s, p50 173 ms |
| RAM còn giữ sau các bài này | 1.822 MB | 1.025 MB | 338 MB |

- Bảng 1.000 dòng chiếm khoảng 240 MB khi Typst dàn trang (chạy lần lượt, mỗi file 140 ms); server dàn trang tối đa một PDF mỗi CPU nên đỉnh RAM tăng theo số CPU. Bộ nhớ đệm memo của Typst giữ phần dàn trang của một tài liệu qua 8 lần chuyển tiếp theo (`EVICT_AGE` trong `crates/typst`), sau đó bộ nhớ được giải phóng.
- glibc giữ luôn bộ nhớ đã giải phóng: sau bảng lớn, chạy thêm 2.000 PDF nhỏ vẫn còn 585 MB. Với mimalloc, bộ nhớ trả lại hệ thống khi server tiếp tục làm việc (211 MB sau cùng số PDF nhỏ đó), và server nhanh hơn ở mọi bài, nên từ 0.1.0-alpha.6 server dùng mimalloc.
- Khi RAM hạn chế (container giới hạn 1 GB trở xuống), đặt `MIMALLOC_PURGE_DELAY=0`: bộ nhớ được trả ngay (145–340 MB sau bảng lớn), đổi lại throughput giảm 10–20% với tài liệu lớn.

**mimalloc 0.1.52 so với 3.7.3** (2027-01-02, cùng máy ảo và cách đo, mỗi bài 6 giây, trung bình ba lượt chạy xen kẽ; hai gói này chứa mimalloc 3.3.2 và 3.7.3):

| Việc | 0.1.52 (đang dùng) | 3.7.3 |
|---|---|---|
| Bảng 1.000 dòng → PDF (Typst), 4 client | 27,8 req/s | 29,6 req/s |
| Bộ nhớ cao nhất | 1.203 MB | 1.013 MB |
| Bộ nhớ còn giữ sau 2.000 PDF nhỏ | 475 MB | 820 MB |
| Bộ nhớ còn giữ sau 10.000 PDF nữa | 411 MB | 701 MB |

- PDF nhỏ chạy nhanh như nhau (chênh trong 2%). Với `MIMALLOC_PURGE_DELAY=0` (mỗi bản hai lượt), 3.7.3 in bảng lớn nhanh hơn 19% và có đỉnh bộ nhớ thấp hơn (558 MB so với 752 MB), nhưng hóa đơn ra PDF chậm hơn 13% và ra DOCX chậm hơn 16%.
- Server giữ bản 0.1.52, vì trả lại bộ nhớ chính là lý do dùng mimalloc. Dependabot chỉ bỏ qua bản 3.7.3; bản kế tiếp cần đo lại theo cùng cách.

Binding Node và Python render nhanh ngang Rust (cùng một code; mỗi lần gọi tốn vài micro giây), và chạy song song được (`renderAsync`; Python nhả GIL). Số của server gồm cả HTTP, JSON và base64; mọi request đều được render, chỉ template đã compile là được cache.
