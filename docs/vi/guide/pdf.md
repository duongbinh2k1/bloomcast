# Xuất PDF

## Nguyên tắc
- **Không tự viết bộ dàn trang docx→PDF đầy đủ** ([ADR 0004](../../adr/0004-pdf-converters.md)). Đó là viết lại Word (shaping, ngắt dòng, bảng, ngắt trang, field…), quá lớn và không tạo khác biệt.
- PDF đi qua trait `Converter`, backend thay thế được.
- **Đường nhanh**: chỉ hỗ trợ một *safe subset* các tính năng Word, dịch sang Typst. Ngoài subset → dự phòng LibreOffice, tạm thời: kế hoạch để Typst là backend duy nhất nằm ở [ADR 0007](../../adr/0007-drop-libreoffice.md) (đề xuất). `docker/compose.yaml` mặc định chạy không cần LibreOffice; `docker/compose.libreoffice.yaml` thêm nó cho PPTX và văn bản hoặc bảng tính ngoài subset.
- Bảng tính và bài trình chiếu (`InputFormat::Xlsx`, `InputFormat::Pptx`) chỉ đi qua LibreOffice: backend Typst trả `Unsupported`, nên `engine=auto` chuyển tiếp.

## Trait
```rust
// crates/convert: object-safe without async_trait.
pub trait Converter: Send + Sync {
    fn name(&self) -> &'static str;   // "typst", "libreoffice"; used by engine= and X-Bloomcast-Engine
    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_>; // Result<Vec<u8>, ConvertError>
    fn gaps(&self, docx: &[u8]) -> Vec<Gap> { Vec::new() } // features it cannot lay out (W201)
}

pub struct ConvertRequest {
    pub input: InputFormat,           // Docx, Xlsx, Pptx
    pub output: OutputFormat,         // Pdf, PdfA2b
}
// ConvertError: Unavailable, Timeout, Backend, Unsupported (auto moves on to the next backend).
```

`Router` thử các backend theo thứ tự auto đã cấu hình và chuyển sang backend kế tiếp khi một backend báo `Unsupported` hoặc lỗi; người dùng có thể ép backend qua tham số `engine=` (khi đó không chuyển).

## Backend

### 1. Typst fast path (thử nghiệm v0.2, ổn định v0.3)
```
DOCX đã render → crate ooxml (bloomcast) → DocModel (safe subset) → mã Typst → typst crate → PDF
```

**Trạng thái (12/2026, crate `bloomcast-typst`, thử nghiệm):** bắt đầu sớm hơn roadmap vì LibreOffice là điểm nghẽn về thông lượng.
- Đã có: `World` (không đọc đĩa, không đồng hồ), `FontSet` (quét thư mục, ánh xạ font Word → font cùng kích thước chữ), khổ giấy/lề, đoạn và run (font, cỡ, đậm/nghiêng/gạch chân/gạch ngang, màu, tô nền, chỉ số trên/dưới, chữ hoa), kế thừa kiểu (docDefaults → chuỗi `basedOn` → kiểu ký tự → định dạng trực tiếp; font theme), căn lề, thụt lề, khoảng cách trước/sau (lấy giá trị lớn hơn ở ranh giới hai đoạn, như Word), giãn dòng theo số đo font (ascent + descent + line gap; mọi dòng, kể cả đoạn một dòng, đều có đủ chiều cao như Word), ngắt trang, bảng (độ rộng cột, thụt lề `tblInd`, viền theo từng cạnh từ kiểu bảng, `tblBorders` và `tcBorders` của từng ô, tô nền ô, gộp ô ngang/dọc, dòng tiêu đề lặp lại, căn dọc), PDF/A-2b, thời gian từng bước.
- Tab stop: mốc trái, giữa, phải với ký tự dẫn chấm, gạch, gạch dưới hoặc chấm giữa, mốc thừa kế từ style (mốc của đoạn thay hoặc xoá mốc ở cùng vị trí), thụt treo cũng là một mốc, và mốc mặc định mỗi `w:defaultTabStop` (settings) sau mốc cuối. Typst không có tab stop, nên đoạn có tab được dàn trong một `context`: đo phần chữ giữa các tab rồi đưa mỗi tab tới mốc của nó. Mốc thập phân được vẽ như mốc phải (`decimal-tabs`). Vị trí bút đi theo dòng: khi phần chữ giữa các tab xuống dòng, điểm kết thúc trên dòng cuối được tìm bằng cách đo, và tab có mốc nằm quá cuối dòng thì sang dòng mới, như Word.
- Xấp xỉ: màu và độ dày viền (luôn là nét đen 0,5pt).
- Cũng đã có: đánh số và gạch đầu dòng (`numbering.xml`: dạng số/chữ/La Mã/bullet, nhãn nhiều cấp như `1.a)`, các danh sách cùng định nghĩa đếm tiếp nhau trừ khi `startOverride` đếm lại, `lvlRestart`, đánh số kiểu legal, bullet font Symbol/Wingdings đổi sang Unicode, nhãn rồi tab tới thụt treo), chú thích cuối trang (footnote của Typst với đường kẻ 2" như Word), từ dài hơn ô bảng được đưa xuống dòng riêng rồi bẻ ở đó (ưu tiên sau dấu gạch chéo hoặc gạch nối, nếu không thì giữa các chữ cái) như Word, lề ô (`tcMar` đè lên `tblCellMar` trực tiếp hoặc từ table style, đè lên mặc định 0,08" của Word), `keepLines`, và `widowControl` (bật trừ khi style hoặc đoạn văn tắt, đúng như Word 2016 và LibreOffice dàn trang; với các đoạn tắt nó, cơ chế tránh dòng lẻ của Typst bị tắt), chiều cao tối thiểu của hàng (`w:trHeight`, giữ bằng một cột rỗng trong ô), và bảng rộng hơn cột được căn phải hoặc căn giữa tràn qua lề trái như Word.
- Header và footer (mặc định/trang đầu/trang chẵn, `titlePg`, `evenAndOddHeaders`, khoảng cách header/footer), field `PAGE`/`NUMPAGES` (dạng phức và dạng đơn; field khác giữ kết quả đã lưu, như Word hiển thị khi chưa cập nhật), ảnh trong dòng và ảnh neo theo đoạn, lề hoặc trang (PNG/JPEG/GIF/SVG/WebP, World giữ trong bộ nhớ), shape đường thẳng được vẽ thành đường (bỏ qua ảnh dự phòng trống của shape), các shape khác vẽ bằng ảnh `mc:Fallback`.
- Viền và nền đoạn văn (`w:pBdr`, `w:shd`): phủ từ thụt lề trái đến phải, lấn ra 1,44pt như Word; viền trái/phải nằm cách chữ `w:space` mà không đẩy chữ, viền trên/dưới chiếm khoảng cách cộng nửa độ dày nét; các đoạn liền nhau cùng viền và thụt lề dùng chung một khung (đường `between`, nền phủ cả khoảng trống giữa các đoạn); nét đơn, chấm, gạch.
- Section: mỗi section có khổ giấy, hướng trang, lề, header/footer riêng (loại nào không khai báo thì kế thừa từ section trước, như Word; "trang đầu" là trang đầu của section) và `pgNumType start`; ngắt sang trang mới, trang chẵn, trang lẻ (thêm trang trống theo bố cục của section trước khi cần).
- Endnote: đánh số theo định dạng trong `w:endnotePr` (mặc định chữ La Mã thường, `numStart`), `w:endnoteRef` trong nội dung lặp lại số đó, in sau section cuối dưới đường kẻ 2" (endnote đặt cuối từng section cũng được in ở cuối văn bản).
- Cột đều nhau (`w:cols`, khoảng cách) và ngắt cột: section bắt đầu trang mới đặt cột cho trang; section liên tục có cột riêng trên trang một cột được đặt trong khối `columns`, nên vẫn ở cùng trang.
- Đường kẻ giữa các cột (`w:sep`) được vẽ ở nền trang, giữa khoảng cách cột, từ đầu vùng cột xuống đáy cột dài nhất trên mỗi trang (dùng dấu ở hai đầu vùng cột, định vị sau khi dàn trang); áp dụng cho cột của trang, cột của section liên tục và cột không đều nhau.
- Các cột trước ngắt section liên tục được cân như Word: khối cột riêng của section liên tục lấy chiều cao nhỏ nhất chứa hết chữ, tìm bằng chia đôi giữa phần chia đều của chữ và chỗ còn lại trên trang (`measure` với chiều cao cho trước trả về cột cao nhất, hoặc đúng chiều cao đó khi chữ không vừa).
- Xấp xỉ: không cân cột khi đó là cột của trang, cột không đều, có dấu ngắt cột, hoặc cao hơn chỗ còn lại trên trang (Word cân trang cuối của chúng; `column-balance`, trường hợp cuối phát hiện sau khi dàn trang); ngắt trang bên trong cột của section liên tục thành ngắt cột (`page-break-in-columns`); ngắt section liên tục (continuous) mà đổi thiết lập trang hoặc header/footer sẽ sang trang mới, vì Typst chỉ đổi trang ở trang mới (`continuous-sections`); ngắt không đổi gì thì bỏ qua; viền đôi được vẽ thành một nét ở giữa dải của nó (`double-borders`); ảnh neo không đẩy chữ sang bên (kiểu bao chữ khác "none" được báo là `text-wrap`); header cao hơn lề trên sẽ đè lên thân văn bản thay vì đẩy xuống.
- Chữ bao quanh ảnh nổi neo vào đoạn văn: với kiểu bao vuông, sát hoặc xuyên và ảnh nằm bên trái hay phải cột, đoạn neo và các đoạn thường sau nó chạy trong cột hẹp hơn bên cạnh ảnh (lưới hai cột) chừng nào dòng còn bắt đầu trên đáy ảnh (tính cả `distB`); đoạn vắt qua đáy ảnh được tách giữa hai từ, tìm bằng cách đo, phần đầu vẫn căn đều. Kiểu trên–dưới đặt ảnh thành một khối riêng phía trên đoạn. Kiểu sát và xuyên đi theo hình chữ nhật của ảnh, không theo đường viền; dòng nằm trên một ảnh đặt thấp hơn trong đoạn cũng chạy cạnh ảnh (`text-wrap-offset`).
- Frame (`w:framePr`, của style và của đoạn gộp từng thuộc tính): các đoạn liên tiếp cùng frame thành một; frame chỉ khai báo kiểu bao chữ thì chảy như đoạn thường, giống Word. Chữ chạy cạnh frame neo theo văn bản, nằm bên trái hay phải cột và có bề rộng (cùng cách dàn với ảnh bao chữ, `w:hSpace` bên cạnh, `w:vSpace` bên dưới); `notBeside` đặt frame trong dòng chảy tại vị trí ngang của nó; `none` đặt frame đè lên chữ, tính từ trang, lề hoặc văn bản. Drop cap: `drop` trải qua `w:lines` dòng đầu của đoạn sau (từ chiều cao chữ hoa tới đường chân chữ của dòng cuối), `margin` nằm ở lề trái. Frame `notBeside` đặt theo trang hay lề được vẽ trong dòng chảy (`frame-position`).
- Chưa có (→ `Error::Unsupported` ở chế độ strict để router chuyển sang LibreOffice): chữ bao quanh ảnh nằm trong ô bảng, header, footer, ảnh nằm giữa hai cột chữ hoặc đặt theo chiều dọc tính từ trang hay lề (`text-wrap`, phát hiện khi sinh mã); frame có chữ chạy cạnh mà đặt theo chiều dọc tính từ trang hay lề, căn giữa, không có bề rộng hoặc nằm ngoài thân văn bản (`frames`); cột không đều nhau mà chữ tràn quá trang hoặc ra khỏi cột cuối (`unequal-columns`, phát hiện sau khi dàn trang), shape không có ảnh dự phòng, shape VML nổi, và ảnh EMF/WMF mà bộ chuyển không đọc được (`images`).
- Cột không đều nhau: Typst chỉ có cột đều, nên nội dung mỗi cột (tới dấu ngắt cột) được đặt vào một ô lưới đúng độ rộng và khoảng cách của cột đó. Word cho ra cùng trang khi mọi cột đều vừa trang; một dấu đặt sau lưới cho biết, sau khi dàn trang, lưới có tràn sang trang sau không, và khi đó strict mode từ chối tài liệu (`unequal-columns`) để chuyển sang LibreOffice.
- Ảnh EMF/WMF (DrawingML, và VML: `w:pict`, cùng ảnh xem trước của đối tượng nhúng trong `w:object`, ví dụ công thức) được chuyển sang SVG bằng crate [`metafile`](https://crates.io/crates/metafile) (Apache-2.0, ghim đúng phiên bản vì crate còn mới và đọc dữ liệu không tin cậy; đầu vào và đầu ra giới hạn 16 MiB; fuzz target `crates/typst/fuzz`). Chọn thay vì `emf-core`/`wmf-core`, vốn panic với khoảng 5% file EMF hỏng và làm mất bitmap nhúng; office2pdf chỉ vẽ một phần đường nét EMF. Lỗi đã biết của `metafile` 1.0.1: khi WMF xoá một đối tượng đang được chọn, ô trong bảng đối tượng không được giải phóng, nên WMF dùng lại ô theo cách này (LibreOffice ghi file như vậy) không chuyển được và tài liệu chuyển sang LibreOffice.
- Server: `BLOOMCAST_FONT_DIR` bật backend dưới tên `engine=typst`. `engine=auto` (mặc định) thử lần lượt các backend trong `BLOOMCAST_AUTO_ORDER` (mặc định `typst,libreoffice`): Typst chuyển ở chế độ strict, văn bản nằm ngoài subset (`ConvertError::Unsupported`) hoặc lỗi của Typst được chuyển sang LibreOffice. Phản hồi ghi backend đã dùng trong `X-Bloomcast-Engine` và, khi phải chuyển, lý do trong `X-Bloomcast-Fallback`; `GET /v1/stats` đếm số lần chuyển theo tính năng từ khi server chạy. Backend được gọi đích danh thì không chuyển: văn bản ngoài subset với `engine=typst` trả `422 UNSUPPORTED_BY_ENGINE`. Tối đa một lượt chuyển mỗi CPU; cache memo của Typst được dọn sau mỗi lần compile (tuổi 8).
- **Bảng tính (XLSX, 12/2026):** `convert_xlsx` in một workbook đã render theo cách Excel dàn trang, không cần LibreOffice. Bộ render của Bloomcast bỏ kết quả đã lưu của công thức, nên backend tự tính: bộ đọc và tính công thức hỗ trợ số học, so sánh, `&`, vùng ở sheet khác, tên định nghĩa, công thức dùng chung và khoảng 80 hàm thông dụng (tổng và đếm có điều kiện, làm tròn, `IF`/`IFERROR`, hàm chuỗi, `TEXT`, tra cứu `INDEX`/`MATCH`/`VLOOKUP`/`HLOOKUP`, ngày tháng), làm tròn trên 15 chữ số có nghĩa như Excel. Mỗi sheet hiện in vùng in (nếu không có thì vùng đã dùng) theo tỉ lệ hoặc fit-to-page, cột chia thành nhóm vừa khổ giấy in từ trái sang phải, ngắt dòng/cột thủ công, dòng tiêu đề lặp mỗi trang, bỏ dòng và cột ẩn, căn giữa ngang, đường lưới. Ô giữ màu nền, viền (thin, medium, thick, gạch, chấm), căn ngang và dọc, thụt lề, xuống dòng, thu nhỏ cho vừa, phông (cả rich text) và màu theme hoặc indexed có tint; độ rộng cột theo quy tắc độ rộng chữ số lớn nhất của Excel. Định dạng số: các phần có điều kiện và màu, phân nhóm, chia tỉ lệ, phần trăm, số mũ, thẻ tiền tệ, ngày, giờ và thời lượng; số rộng hơn ô hiện bằng `#`. Chữ không xuống dòng tràn sang ô trống bên cạnh và bị cắt ở ô có nội dung. Định dạng có điều kiện với quy tắc `cellIs` và `expression` áp dụng phông và màu nền. Đầu trang/chân trang in ba phần trái/giữa/phải với số trang, tổng số trang, tên sheet và mã phông.
- Ngoài subset bảng tính (→ `Error::Unsupported`, để `engine=auto` chuyển sang dự phòng): biểu đồ, ảnh và hình vẽ (`drawings`), hàm bộ tính chưa biết hoặc tham chiếu vòng (`formulas`), phân số và các định dạng số chưa hiện được (`number-formats`), định dạng có điều kiện khác `cellIs`/`expression` (data bar, thang màu, bộ biểu tượng, `conditional-formats`), style của table (`table-styles`), trường ngày, giờ, tên file và ảnh trong đầu trang (`header-fields`), đầu trang khác nhau cho trang đầu/chẵn/lẻ (`header-variants`), chữ xoay (`rotated-text`) và in tiêu đề dòng/cột (`headings`). Xấp xỉ: cột tiêu đề, thứ tự trang dọc rồi ngang, căn giữa dọc, nền hoa văn (vẽ bằng màu trước), căn kiểu fill và viền từ định dạng có điều kiện. Với fixture `spreadsheet-report`, PDF mất khoảng 15 ms và điểm giống bố cục 0,86 so với bản của LibreOffice; phần lớn khác biệt là độ rộng cột, do LibreOffice làm tròn độ rộng của Excel theo cách khác. PPTX vẫn qua LibreOffice.
- Đo trong cùng máy ảo podman 4 CPU, mỗi request dữ liệu khác nhau: tài liệu nhỏ một trang **khoảng 936 PDF/giây, p50 16 ms** (LibreOffice: khoảng 12 PDF/giây, p50 0,6 s); bảng 1.000 dòng **khoảng 4,8 PDF/giây** (LibreOffice khoảng 1,7) — bảng lớn bị giới hạn bởi bước dựng bảng của Typst (khoảng 350 ms lần đầu, khoảng 200 MB trong lúc dựng). Bốn mẫu riêng chuyển trong 9–28 ms mỗi file (lần đầu, chế độ best-effort).
- So với Word (12/2026, ba template thật điền dữ liệu mẫu, xuất PDF bằng Word 2016): cả ba cùng số trang, cùng từ và ký tự (Word ghi một số chữ hoa có dấu ở dạng tổ hợp, engine ở dạng NFC), dòng lệch ngang không quá 0,6pt và theo chiều dọc phần lớn trong 1pt (nhiều nhất ~3pt); mọi chỗ ngắt trang so được đều rơi đúng cùng một từ. Để được như vậy phải theo đúng quy tắc của Word về: chiều cao dòng không có chữ (theo run lớn nhất, run rỗng không tính), viền bảng chiếm chiều cao riêng (viền trên của mỗi hàng và viền dưới của bảng), dấu cách cuối đoạn được tràn qua lề, hàng `w:cantSplit`, đường phân cách chú thích là một dòng đoạn văn kiểu mặc định, dòng chú thích theo khoảng dòng của Word, và header/footer cao hơn lề thì đẩy phần thân ra. LibreOffice cũng không khớp hoàn toàn: trên cùng các file, nó ngắt sớm bảy từ ở một trang của template khác.
- **Tự viết**, đọc code [office2pdf](https://github.com/developer0hye/office2pdf) (Apache-2.0, đã làm DOCX → Typst) làm tài liệu tham khảo — xem [ADR 0004](../../adr/0004-pdf-converters.md). Ghi chú học được ở `../notes/office2pdf.md` (viết trong M0).
- Dùng chung crate `ooxml` với core (không dùng `docx-rs`) → linter và converter nhận diện tính năng giống hệt nhau, W201 chính xác.
- Tự implement trait `World` của Typst: font từ `FontSet`, không đọc file/mạng; pin `typst` + `typst-pdf` cùng phiên bản.
- Sinh **mã Typst dạng văn bản** (dễ debug: dump được file `.typ` khi so fidelity). Text người dùng đưa vào dạng **chuỗi code-mode** (`#"..."`) thay vì markup để tránh cả lớp lỗi escape mà office2pdf gặp (xem `../notes/office2pdf.md` §5).
- World không đọc đĩa, `today()` trả `None`, evict cache comemo định kỳ trên server.
- Font nạp từ `FontSet` (không đọc font hệ thống trên server). office2pdf có sẵn bộ font fallback nhúng của Typst.
- Thứ tự làm subset: trang/lề → đoạn + run (font, đậm/nghiêng, màu, căn lề) → style kế thừa → bảng (độ rộng, viền, nền, gộp ô, header lặp) → danh sách → ảnh inline → header/footer + PAGE/NUMPAGES.
- **Safe subset** (mục tiêu ban đầu; phần trạng thái ở trên liệt kê những gì đã làm thêm):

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

- **Ngoài subset** (→ LibreOffice): textbox, chữ bao quanh ảnh mà backend không dàn được (ảnh trong ô bảng, căn giữa hoặc đặt theo trang), cột không đều nhau mà chữ chảy từ cột này sang cột kia, SmartArt, biểu đồ, WordArt, field phức tạp (TOC…).
- `/v1/lint` của server ghi cảnh báo W201 cho từng tính năng ngoài subset (`Converter::gaps`, `bloomcast_typst::subset_gaps`: tìm khi đọc tài liệu và sinh markup, không cần dàn trang; `describe` gọi tên từng tính năng cho người soạn template). CLI và binding Node không mang backend Typst nên không báo cảnh báo này.
- Ưu tiên mở rộng subset theo template thật: **đường kẻ ngang neo** dưới quốc hiệu/tiêu ngữ (gần như văn bản hành chính VN nào cũng có) và **footnote** (`../notes/template-survey.md` §3).

### 2. LibreOffice qua Gotenberg (v0.1, mặc định ban đầu)
- Gọi `POST /forms/libreoffice/convert` của Gotenberg (MIT) qua HTTP. Image `gotenberg/gotenberg:9` (khoảng 1,6 GB khi giải nén; `docker/gotenberg.Dockerfile` thêm các font tương thích kích thước). Gotenberg 8 và 9 đều chạy: PDF/A được yêu cầu bằng trường `pdfa` ở bản 8 và `nativePdfa` ở bản 9, chọn theo `GET /version`.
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
