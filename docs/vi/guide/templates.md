# Cú pháp template

> Đây là **nguồn sự thật** cho parser. Mọi thay đổi phải cập nhật file này + fixture tương ứng.
> Cú pháp lấy cảm hứng từ Handlebars (xem [ADR 0003](../../adr/0003-handlebars-like-syntax.md)).

## 1. Dấu phân cách
- Mặc định: `{{` và `}}`. Cấu hình được (vd. `[[ ]]`).
- Khoảng trắng trong tag được bỏ qua: `{{ ten }}` ≡ `{{ten}}`.
- Escape dấu mở: `\{{` → in ra `{{` nguyên văn.
- Chuỗi literal dùng `"…"` hoặc ngoặc kép kiểu Word `“…”`; `\"` và `\\` là escape trong chuỗi. Dấu đóng nằm trong chuỗi không kết thúc tag: `{{x ?? "}}"}}`.
- Tên field được chứa chữ Unicode, chữ số và `_` (không bắt đầu bằng chữ số).

## 2. Biến
```
{{ten}}
{{khach_hang.dia_chi.tinh}}
{{items[0].ten}}
{{ghi_chu ?? "Không có"}}        giá trị mặc định khi null/thiếu
```
- Đường dẫn: `.` cho field, `[n]` cho chỉ số mảng.
- Giá trị được chuyển thành chuỗi; **giữ nguyên định dạng của run chứa tag**.
- Ký tự `\n` trong dữ liệu → xuống dòng mềm (`<w:br/>`) trong cùng đoạn.
- Thiếu field: chế độ `lenient` (mặc định) → chuỗi rỗng + cảnh báo W101; chế độ `strict` → lỗi E011. Không cảnh báo khi tag có giá trị dự phòng (`?? "…"`, `| default:"…"`) hoặc trong điều kiện (`{{#if x}}` mà thiếu `x` thì đơn giản là sai).
- Số in đúng như trong JSON (`1500`, `1.5`), boolean in `true`/`false`, `null` in ra rỗng. In một mảng hoặc object → W102 (E011 ở chế độ strict) và không in gì.
- Văn bản được chuẩn hóa NFC; tab thành `<w:tab/>`; ký tự XML không cho phép bị bỏ.
- Mảng giá trị đơn cần alias để in từng phần tử: `{{#each tags as |t|}}{{t}}{{/each}}`.

## 3. Vòng lặp
```
{{#each items}} ... {{/each}}
{{#each items as |item i|}} {{i}}. {{item.ten}} {{/each}}
```
Biến phụ trong vòng lặp: `{{@index}}` (từ 0), `{{@number}}` (từ 1), `{{@first}}`, `{{@last}}`, `{{@length}}`.
Truy cập phạm vi ngoài: `{{../cong_ty}}` hoặc `{{@root.cong_ty}}`.
Mảng rỗng: `{{#each items}}...{{else}}Không có dữ liệu{{/each}}` (không dùng `{{else if}}` trong `#each`).
Khối lồng nhau tối đa 32 cấp (E007), và các vòng lặp trong một part đi qua tối đa 1.000.000 phần tử tổng cộng, vòng lồng nhau tính mỗi lần (E007 khi render). Một thẻ có tối đa 256 toán tử (`and`, `not`, `+`, `??`, `sum`…) và 32 cặp ngoặc lồng nhau (E001).

### Quy tắc phạm vi lặp (scope) — quan trọng
Engine xác định **đơn vị được nhân bản** dựa vào vị trí tag mở/đóng:

| Vị trí `{{#each}}` và `{{/each}}` | Đơn vị nhân bản |
|---|---|
| Cùng một đoạn văn | Phần nội dung giữa hai tag (inline) |
| Ở hai đoạn khác nhau (không trong bảng) | Các đoạn từ đoạn chứa tag mở đến đoạn chứa tag đóng |
| Cùng một hàng bảng (ô đầu và ô cuối, hoặc cùng ô) | **Hàng bảng** |
| Ở hai hàng khác nhau của cùng bảng | Các hàng từ hàng mở đến hàng đóng |
| Bao quanh cả bảng | Cả bảng |
| Đánh dấu tường minh | `{{#each items scope="row"}}`, `"paragraph"`, `"table"`, `"inline"`, `"section"`, `"slide"` (bài trình chiếu, §12) |

Bộ dò scope đi xuyên content control (`w:sdt`/`w:sdtContent`, kể cả loại bị khóa do Google Docs sinh).
Đoạn văn/hàng chỉ chứa tag điều khiển (không có nội dung khác) sẽ bị **xóa** sau khi render để không để lại dòng trống.

Chi tiết:
- "Tag điều khiển" là tag khối (`#each`, `#if`, `#unless`, `else`, `/…`) và comment `{{! }}`. Đoạn chỉ chứa comment cũng bị xóa.
- Tag mở hoặc đóng nằm chung đoạn/hàng với nội dung khác thì giữ nguyên chỗ: đoạn/hàng đó thuộc đơn vị được lặp, chỉ bỏ tag.
- Ô bảng luôn giữ lại đoạn cuối cùng (Word bắt buộc), kể cả khi đoạn đó chỉ chứa tag điều khiển.
- Trong khối theo đoạn hoặc theo hàng, `{{else}}`/`{{else if}}` phải nằm riêng một đoạn hoặc một hàng (nếu không: E005); khối inline thì `{{else}}` đặt ở đâu trong đoạn cũng được.
- Khối inline cần mọi tag của nó nằm dưới cùng loại phần tử: không được một tag trong hyperlink, tag kia ở ngoài (E005).
- Các khối dùng chung một đoạn đánh dấu (`{{/if}}{{#if b}}`, hoặc `{{#if a}}{{#each items}}`) vẫn chạy đúng: thứ tự lồng nhau theo thứ tự tag.
- `scope="section"` lặp (hoặc ẩn) cả section: các đoạn và bảng từ tag mở tới tag đóng, ngoài bảng, với điều kiện đoạn cuối của mỗi nhánh mang dấu ngắt section (Word: Layout → Breaks → Next page) — là đoạn ngay trước tag đóng, hoặc chính đoạn chứa tag đóng. Mỗi bản sao khi đó là một section riêng với khổ giấy, hướng trang, lề, header và footer của section đó. Không thì báo E005.
- Đoạn đánh dấu (chỉ chứa tag điều khiển) mà mang dấu ngắt section thì không bao giờ bị xóa, vì xóa sẽ gộp hai section: nó nằm lại ngoài khối, để trống, nên ẩn hay lặp khối vẫn giữ đúng một dấu ngắt. Ngoại lệ là đoạn đóng của khối `scope="section"`, vì đó chính là dấu ngắt của các bản sao.
- `scope=` dùng được với `#each`, `#if` và `#unless`. Ví dụ: trong một ô, `{{#if note scope="paragraph"}}` … `{{/if}}` chỉ ẩn các đoạn đó (không có nó thì hai đoạn trong cùng một ô nghĩa là cả hàng).

### Gộp ô dọc
```
| {{#each items as |it| merge="area"}}{{it.area}} | {{it.name}} | {{it.price | money}}{{/each}} |
```
- `merge="field"` trên vòng lặp lặp **một hàng bảng**: các hàng liền nhau có `field` cùng giá trị thành một ô cao (`w:vMerge`) ở mọi cột của hàng có hiển thị field đó (`{{field}}`, hoặc `{{alias.field}}`). Hàng đầu của nhóm giữ nội dung; các ô bên dưới tiếp tục ô gộp và bị làm trống (giữ thuộc tính của đoạn đầu tiên). Các cột khác không đổi.
- Giá trị `null` hoặc thiếu thì không bao giờ gộp, và chỉ các hàng kề nhau mới gộp: hãy sắp xếp dữ liệu theo field trước (`A, A, B, A` ra ba nhóm).
- Giá trị là tên một field của phần tử (`merge="area"` hoặc `merge="it.area"`), không có formatter. Hàng đánh dấu ở trên và dưới hàng đó vẫn được. Dùng trên vòng lặp theo đoạn hoặc inline, vòng lặp nhiều hàng, hoặc khi không ô nào hiển thị field: E005.
- Thuộc tính ô (độ rộng, viền, nền, căn dọc) được giữ; `w:vMerge` được đặt đúng chỗ giữa chúng. Hiện mỗi vòng lặp một field (nhóm lồng nhau: v1).

## 4. Điều kiện
```
{{#if co_giam_gia}} ... {{else if loai == "VIP"}} ... {{else}} ... {{/if}}
{{#unless da_thanh_toan}} Chưa thanh toán {{/unless}}
```
Biểu thức hỗ trợ: `==`, `!=`, `>`, `>=`, `<`, `<=`, `and`, `or`, `not`, `??`, ngoặc `()`, literal chuỗi/số/`true`/`false`/`null`.
Độ ưu tiên, từ thấp đến cao: `or`, `and`, `not`, so sánh (không nối chuỗi: `a == b == c` là lỗi), `??`, `+ -`, `* / %` (§8 Phép tính). Một khối có tối đa một `{{else}}`, đặt sau mọi `{{else if}}`.
Truthy: khác `null`, `false`, `0`, `""`, mảng rỗng (field thiếu là falsy).
So sánh: số theo giá trị (`3 == 3.0`), chuỗi theo thứ tự code point; giá trị khác kiểu không bao giờ bằng nhau (`3 == "3"` là sai) và không so lớn nhỏ được. Field thiếu được so như `null`.
Lặp qua `null` hoặc field thiếu thì render nhánh `{{else}}`; qua thứ khác không phải mảng → W102 (E011 ở chế độ strict), render như rỗng.
Phạm vi ẩn/hiện theo cùng quy tắc như vòng lặp (inline / đoạn / hàng / bảng), kể cả tùy chọn `scope=`.

## 5. Formatter (pipe)
```
{{tong | money}}                         → 51.500.000 ₫
{{tong | money:"VND":"code"}}            → 51.500.000 VND
{{tong | words:"vi":"đồng"}}             → Năm mươi mốt triệu năm trăm nghìn đồng
{{ngay | date:"DD/MM/YYYY"}}
{{ngay | date:"[ngày] D [tháng] M [năm] YYYY"}}   → ngày 12 tháng 12 năm 2026
{{so | number:2}}                        → 1.234,57
{{ten | upper}}  {{ten | lower}}  {{ten | title}}
{{mo_ta | truncate:100}}
{{x | default:"—"}}
{{da_dong_y | checkbox}}                 → ☒ nếu truthy, ☐ nếu không
```
Có thể nối: `{{ten | trim | upper}}`.
Locale mặc định `vi-VN` (cấu hình được). Formatter tùy chỉnh đăng ký qua API của host.

Chi tiết:
- **Locale**: `vi-VN` (`1.234,5`, `51.500.000 ₫`, `DD/MM/YYYY`) và `en-US` (`1,234.5`, `$1,234.50`, `MM/DD/YYYY`); locale khác là E010.
- **Số** lấy theo chuỗi trong JSON, không qua số thực nhị phân, làm tròn nửa xa số 0: `1.005 | number:2` → `1,01`. Số nằm trong chuỗi (`"51500000"`) cũng dùng được.
- `number` không có số chữ số thì giữ nguyên phần thập phân của giá trị; `number:N` làm tròn N chữ số (0–20).
- `money:"MÃ":"cách hiển thị"`: loại tiền (mặc định theo locale, VND với vi-VN) và cách hiển thị `symbol` (mặc định), `code` hoặc `none`. VND, JPY, KRW không có phần thập phân; tiền khác có hai chữ số. Mã lạ thì in chính mã làm ký hiệu.
- `date` đọc chuỗi ISO: `2026-12-12`, `2026-12-12T08:30:00`, có thể kèm múi giờ (`Z`, `+07:00`) nhưng bị bỏ qua (giờ in đúng như chuỗi). Token: `YYYY YY MM M DD D HH H mm m ss s`; chữ trong `[…]` in nguyên văn. Không ghi định dạng thì dùng định dạng của locale.
- `words:"vi":"đơn vị"` đọc số bằng tiếng Việt, viết hoa chữ cái đầu (dùng `| lower` để viết thường), rồi thêm đơn vị nếu có. Quy ước: "linh" khi hàng chục bằng 0 (`101` → "một trăm linh một"), "mốt"/"lăm" sau hàng chục, "bốn" (không dùng "tư"), "nghìn", bỏ qua nhóm toàn số 0 (`1000005` → "một triệu không trăm linh năm"), "tỷ" lặp lại cho số lớn hơn (`10^12` → "một nghìn tỷ"), "âm" cho số âm, "phẩy" trước phần thập phân (`2,05` → "hai phẩy không năm"). Hiện chỉ hỗ trợ `"vi"`.
- `default:"x"` thay giá trị thiếu, `null` hoặc rỗng. `money`, `number`, `date`, `words` gặp giá trị thiếu hoặc `null` thì không in gì (W101 đã báo field thiếu).
- Giá trị formatter không dùng được (`"n/a" | money`, ngày sai, formatter của host trả lỗi) → W102 và in giá trị chưa định dạng; E011 ở chế độ strict.
- **Formatter của host** (`Options::with_formatter(name, |value, args| …)`) nhận giá trị và các đối số đã tính, trả về một giá trị JSON; trùng tên với formatter có sẵn thì thay thế formatter đó.

## 6. Ảnh
```
{{%logo}}
{{%chu_ky width="4cm" height="auto"}}
```
- **Trong văn bản**: ảnh được chèn inline ngay vị trí tag, theo định dạng đoạn chứa nó (căn lề, giãn dòng). Thường tag đứng riêng trong một đoạn hoặc ô bảng. Dùng được trong header/footer và trong vòng lặp.
- **Thay ảnh mẫu**: đặt tag vào *alt text* của ảnh (Word: chuột phải → Edit Alt Text). Ảnh giữ nguyên kích thước, viền, kiểu bao chữ và vị trí; chỉ thay nội dung ảnh, tag được xóa khỏi alt text (các chữ khác giữ lại). Trong alt text chỉ được đặt tag ảnh (E001), và chỉ trên ảnh (không phải shape hay text box).
- **Kích thước**: `width`, `height` theo `cm`, `mm`, `in`, `pt`, `px` (96 dpi) hoặc `auto`. Ghi một chiều thì chiều kia theo tỷ lệ ảnh. Không ghi chiều nào: tag trong văn bản dùng kích thước gốc của ảnh ở 96 dpi, ảnh mẫu giữ kích thước của ảnh mẫu. Kích thước sai hoặc cả hai `auto` → E001 lúc compile.
- **Dữ liệu**: `{ "data": "<base64>" }` (cũng nhận URL dạng `data:image/png;base64,…`) hoặc `{ "ref": "id" }` do host phân giải (`Options::with_image_resolver`; CLI: `--image-dir`, chỉ đọc file nằm trong thư mục đó). **Core không tự tải URL**; server có thể tải URL nếu bật cấu hình và có allowlist.
- Định dạng: PNG, JPEG, GIF, BMP, nhận diện theo nội dung byte (không theo loại khai báo); tối đa 32 MiB mỗi ảnh. Một ảnh dùng nhiều lần chỉ lưu một lần.
- Thiếu field → W101; `null` → không có ảnh, không cảnh báo; dữ liệu không dùng được (không phải base64, không phải ảnh, không có resolver, resolver báo lỗi) → W102. Cả ba trường hợp: tag trong văn bản không in gì, ảnh mẫu giữ nguyên. Chế độ strict: E011.

### Mã QR và mã vạch
```
{{%qr don.link width="3cm"}}
{{%qr bi_mat level="H"}}
{{%barcode don.ma height="1.5cm"}}
```
- `{{%qr path}}` vẽ mã QR (chế độ byte, UTF-8) từ text của giá trị; `{{%barcode path}}` vẽ mã vạch Code 128 (ASCII in được, dãy chữ số được gói hai số một nhóm vạch). Chúng là ảnh giống tag `{{%…}}`: trong văn bản, trong alt text để thay ảnh mẫu (giữ kích thước), với `width`/`height`.
- `level="L|M|Q|H"` chọn mức sửa lỗi của QR (mặc định `M`; `H` chịu được khoảng 30% hư hỏng, khi in logo đè lên hoặc nhãn dễ trầy). Dùng phiên bản QR nhỏ nhất (1–40) chứa được text.
- Kích thước tự nhiên ở 96 dpi: 4 px mỗi module QR với lề 4 module (một link ngắn khoảng 3,5 cm), mã vạch 2 px mỗi module và cao 60 px với lề 10 module. Khi in nên đặt `width`: máy quét cần module tối thiểu khoảng 0,3 mm.
- Giá trị là text, số hoặc boolean (in ra như `{{x}}`). Text rỗng hoặc null không vẽ gì; list hoặc object, text quá dài cho QR (2.953 byte ở mức `L`), hoặc text mã vạch không chứa được (ngoài ASCII, quá 200 ký tự) → W102 (E011 ở chế độ strict).
- `qr` và `barcode` theo sau là một path mới là tag mã; `{{%qr}}` và `{{%qr width="2cm"}}` vẫn là ảnh của trường tên `qr`.

### Ngắt trang
```
{{#each letters}}
{{#unless @first}}{{pagebreak}}{{/unless}}Thư {{@number}} …
{{/each}}
```
- `{{pagebreak}}` ngắt trang ngay tại chỗ, trong cùng run (`<w:br w:type="page"/>`); phần chữ sau nó trong đoạn bắt đầu trang mới. Dùng được trong vòng lặp và điều kiện như mọi tag.
- Đặt nó ở **đầu** đoạn cần mở trang mới. Nếu đặt cuối đoạn, hoặc đứng một mình trong đoạn, phần còn lại của đoạn đó sang trang mới; Word 2016 không dành dòng nào cho phần còn lại rỗng, nhưng nếu ở đó còn chữ hoặc kiểu đoạn khác thì chính nó mở trang.
- Chỉ `pagebreak` đứng riêng mới là tag; field trùng tên vẫn dùng được qua `{{@root.pagebreak}}` hoặc `{{pagebreak | upper}}`. Word bỏ qua ngắt trang trong ô bảng, header và footer.

### Template con
```
{{#each items as |it|}}
{{> item-line}}
{{/each}}
{{> general-terms}}
```
- `{{> ten}}` chèn phần thân của một template khác (đoạn văn, bảng) **lúc compile**, thay cho đoạn chứa tag. Các tag của nó được compile như một phần của template chính, trong phạm vi dữ liệu nơi tag đứng: trong vòng lặp thì thấy phần tử, bí danh vòng lặp và `@index`/`@number`. Schema, `lint` và `validate` đều tính cả chúng.
- Template con có thể dùng template con khác, sâu tối đa 8 cấp (template tự gọi chính nó sẽ dừng ở đó với E012). Template đã compile liệt kê các tên đã dùng (`CompiledTemplate::partials`): khi một trong số đó đổi thì phải compile lại (server tự làm việc này).
- Tag phải **đứng một mình trong đoạn của nó**, ở thân tài liệu, ô bảng hoặc content control, và không nằm trong đoạn kết thúc một section (đoạn đó giữ thiết lập trang). Chỉ ở thân tài liệu chính: không dùng trong header, footer hay ghi chú.
- Thiết lập trang riêng của template con (`w:sectPr`) bị bỏ; style của template chính được dùng (style mà template chính không định nghĩa thì về Normal). Chưa dùng được trong template con: ảnh, liên kết và mọi thứ trỏ tới file riêng của nó, danh sách đánh số theo định nghĩa numbering riêng của nó; hãy dùng list style của template chính.
- Tên: chữ, số, `.`, `_`, `-`, bắt đầu bằng chữ hoặc số, tối đa 64 ký tự (sai thì E001), nên tên là tên file hoặc id template lưu sẵn. Lấy từ đâu tùy host (core không làm I/O): `Options::with_partials` (closure hoặc map tên → byte .docx); CLI `--partials DIR` đọc `DIR/<ten>.docx`, mặc định là thư mục của template; server dùng version mới nhất của template lưu sẵn có id đó.
- Lỗi là **E012**: không có template con tên đó, tag không đứng một mình trong đoạn hoặc sai chỗ, lồng quá sâu, nội dung template con chưa mang được. Lỗi ở tag của chính template con được báo như của template chính, với vị trí trong tài liệu chính đã ghép.

## 7. Rich text / HTML
```
Ghi chú: {{~tom_tat}}
{{~noi_dung}}
```
Giá trị là văn bản HTML. Tập con được hỗ trợ: `p`/`div`, `br`, `b`/`strong`, `i`/`em`, `u`/`ins`, `s`/`strike`/`del`, `a href`, `ul`/`ol`/`li` (lồng nhau), `h1`–`h3`, `table`/`tr`/`td`/`th` (cơ bản). Thẻ khác bị bỏ, giữ text; `script`, `style` và chú thích bị bỏ cùng nội dung. Khoảng trắng gộp lại như trình duyệt; các entity thông dụng (`&amp;`, `&lt;`, `&nbsp;`, `&#…;`) được giải mã. HTML hỏng vẫn được đọc hết mức có thể, không bao giờ báo lỗi.
- **Nằm trong đoạn văn** (có text hoặc tag khác xung quanh): HTML thành các run thay chỗ tag. Mỗi run giữ định dạng của run chứa tag (font, cỡ, màu…) và thêm đậm, nghiêng, gạch chân hoặc gạch ngang. Đoạn và mục danh sách thành ngắt dòng (mục giữ ký hiệu dạng text: `•`, `1.`), tiêu đề in đậm, ô bảng cách nhau bằng tab và hàng bằng ngắt dòng.
- **Đứng một mình trong đoạn** (không có gì khác hiện ra, không có bookmark hay field, không phải đoạn kết thúc section): đoạn chứa tag được thay bằng một đoạn cho mỗi đoạn HTML, tiêu đề hoặc mục danh sách, mỗi đoạn giữ thuộc tính đoạn của template (căn lề, giãn dòng, thụt lề) và định dạng run. Tiêu đề in đậm cỡ 16/14/12 pt và đi liền đoạn sau; mục danh sách có ký hiệu và thụt treo (0,5" mỗi cấp, thay cho đánh số của đoạn template); bảng có viền đơn và các cột bằng nhau, rộng bằng chỗ đặt tag (ô bảng, hoặc vùng chữ của trang). Giá trị rỗng để lại một đoạn trống với thuộc tính của template.
- **Liên kết**: chỉ địa chỉ `http:`, `https:` và `mailto:` thành hyperlink (xanh, gạch chân, mỗi địa chỉ một relationship external); địa chỉ khác, và link nằm sẵn trong hyperlink hoặc field, thành text thường.
- Giá trị: text là HTML; số hoặc boolean in như text; null không in gì; thiếu trường là W101, list hoặc object là W102 (E011 ở chế độ strict). Schema chấp nhận như `{{x}}`.

## 8. Phép tính (hạn chế)
```
{{it.sl * it.don_gia | number}}
{{tam_tinh * (1 + thue_suat) | money}}
{{it.sl * it.don_gia * (100 - (it.chiet_khau ?? 0)) / 100}}
{{sum items "thanh_tien" | money}}   {{count items}}   {{avg diem}}   {{max items "gia.net"}}
{{#if sl * don_gia > 1000000}} … {{/if}}
```
- Toán tử `+`, `-`, `*`, `/`, `%` (phần dư), có ngoặc; `*`, `/`, `%` ưu tiên hơn `+`, `-`, và các toán tử này ưu tiên hơn `??` (nên viết `(gia ?? 0) * sl`). `a -1` là phép trừ; `-1` sau toán tử hoặc `(` là số âm.
- Số thập phân chính xác: toán hạng được đọc từ text JSON (`0.1 + 0.2` là `0.3`, `19.99 * 3` là `59.97`); text chứa số (`"1500"`) được tính như số. Phép chia giữ 10 chữ số thập phân (làm tròn nửa xa số 0, bỏ số 0 cuối): làm tròn để hiển thị bằng `number:2` hoặc `money`. Kết quả có tối đa khoảng 38 chữ số có nghĩa.
- Hàm gộp trên danh sách: `sum`, `count`, `min`, `max`, `avg`, theo sau là danh sách và tùy chọn tên trường của mỗi phần tử trong ngoặc kép (path có dấu chấm: `"gia.net"`). Giá trị null và thiếu bị bỏ qua; `count ds` đếm số phần tử, `count ds "f"` đếm phần tử có giá trị. Với danh sách rỗng, `sum` và `count` là 0, `min`, `max` và `avg` là null. Trường tên `sum`, `count`… vẫn là trường khi không có gì theo sau (`{{count}}`, `{{count | number}}`).
- Kết quả in như số (`2.5`, `-3`) và đi qua formatter; dùng được trong điều kiện và so sánh.
- Lỗi thì không in gì (kết quả là null, nên `??` có thể thay thế): toán hạng không phải số, danh sách không phải list, chia cho 0, kết quả quá lớn → W102; trường thiếu trong phép tính được in → W101 (trong điều kiện thì không báo, như mọi phép thử). Chế độ strict: E011. Toán hạng null cho kết quả null, không cảnh báo.
- Schema: toán hạng của phép tính được in là số (hoặc text chứa số) và bắt buộc; danh sách của hàm gộp là list có trường của phần tử là số, không bắt buộc với từng phần tử.
- Chưa hỗ trợ: nối chuỗi, hàm khác ngoài năm hàm gộp, cộng một cột tính toán (`sum` đọc trường dữ liệu, không đọc biểu thức), biến.

## 9. Lỗi & cảnh báo
Mỗi lỗi có: mã lỗi, thông điệp tiếng Việt/Anh, **vị trí** (part, trang ước lượng, đoạn/bảng/hàng/ô, đoạn văn bản xung quanh).
Ví dụ: `E002 Tag {{#each items}} chưa được đóng — document.xml, bảng 1, hàng 2, ô 1: "…{{#each items}}{{ten}}…"`

| Mã | Ý nghĩa |
|---|---|
| E001 | Cú pháp tag sai |
| E002 | Khối chưa đóng |
| E003 | Đóng sai khối (`{{/if}}` cho `{{#each}}`) |
| E004 | Formatter không tồn tại |
| E005 | Phạm vi khối không hợp lệ (vd. mở trong bảng, đóng ngoài bảng) |
| E006 | Định dạng file không hỗ trợ (vd. `.doc` Word 97-2003, file mã hóa) → hướng dẫn lưu lại thành `.docx` |
| E007 | Gói vượt giới hạn an toàn (`../DESIGN.md` §Giới hạn an toàn: kích thước, số entry, dung lượng giải nén, tỉ lệ nén) |
| E008 | Gói hỏng hoặc không an toàn: zip hỏng, tên part không an toàn/trùng, XML có DOCTYPE, thiếu part bắt buộc |
| E009 | Tag chứa phần tử không phải chữ (tab, xuống dòng, ảnh, field) giữa hai dấu mở/đóng |
| E010 | Tùy chọn engine không hợp lệ (vd. delimiter rỗng hoặc mở/đóng giống nhau) |
| E011 | Lỗi dữ liệu ở chế độ `strict`: thiếu field (W101) hoặc sai kiểu (W102) |
| E012 | Lỗi template con (§6 Template con): không tìm thấy, tag không đứng một mình trong đoạn hoặc nằm trong header, lồng quá sâu, nội dung chưa mang được |
| E999 | Lỗi nội bộ (bug của Bloomcast), hoặc tính năng chưa cài đặt |
| W101 | Field không có trong dữ liệu (lenient) |
| W102 | Giá trị sai kiểu: in một mảng/object, lặp qua thứ không phải mảng, giá trị formatter không dùng được, dữ liệu ảnh không dùng được (lenient) |
| W103 | Tag trải qua nhiều run khác định dạng → output lấy định dạng của run đầu; báo hai `rPr` khác nhau để người soạn sửa |
| W104 | Template có comment mà `strip_comments` bị tắt → ghi chú nội bộ nằm trong mọi văn bản sinh ra. `strip_comments` (bật mặc định) xóa part comment, relationship, content type và các dấu comment |
| W105 | Template còn thay đổi được theo dõi (track changes: chèn, xoá, đổi định dạng) → chúng nằm lại trong mọi tài liệu sinh ra dưới dạng revision; mỗi part một cảnh báo, tại thay đổi đầu tiên, kèm số lượng. Hãy chấp nhận hoặc từ chối chúng trong Word trước khi lưu template |
| W201 | Dùng tính năng mà một backend PDF không dàn được (subset của Typst) → với `engine=auto` PDF đi backend kế tiếp (LibreOffice), nếu chỉ có backend đó thì PDF lỗi. Do `/v1/lint` của server báo, theo các backend server có, mỗi tính năng một cảnh báo; cột không đều tràn trang chỉ lộ ra lúc chuyển đổi |

## 10. Suy ra JSON Schema
`CompiledTemplate::schema()` (CLI `bloomcast schema`, `POST /v1/schema`, Node `tpl.schema()`) trả JSON Schema (draft 2020-12) của dữ liệu, suy từ tag của mọi part (cả header và footer). Một giá trị phải hợp với mọi tag dùng nó:

| Cách dùng | Chấp nhận |
|---|---|
| In ra: `{{x}}`, `{{x \| upper}}` | string, number, boolean hoặc null |
| `{{x \| money}}`, `number`, `words`; toán hạng của `{{a * b}}`, phần tử của `{{sum xs "f"}}` | number, chuỗi chứa số (`pattern`), hoặc null |
| `{{x \| date}}` | chuỗi ngày ISO (`pattern` kiểm phần đầu `YYYY-MM-DD`) hoặc null |
| `{{#if x}}`, phép so sánh, `??`, `{{x \| default}}`, `{{x \| checkbox}}`, đối số formatter | bất kỳ |
| `{{#each x}}` | list hoặc null; thân vòng lặp mô tả `items` |
| `{{x.y}}` | object (`properties`) |
| `{{x[0].y}}` | list có phần tử chứa `y` (không bắt buộc: không phải phần tử nào cũng có) |
| `{{%x}}` | `{"data": …}` hoặc `{"ref": …}`, hoặc null |
| `{{%qr x}}`, `{{%barcode x}}` | string, number, boolean hoặc null |

- **Bắt buộc** (`required`): field mà một tag luôn được render sẽ báo thiếu (W101): không nằm trong `#if`/`else`, không chỉ dùng để kiểm tra hay có giá trị dự phòng. Đường dẫn ra ngoài vòng lặp (`../x`, `@root.x`) không bắt buộc vì vòng lặp có thể rỗng; trong vòng lặp, field của chính phần tử là bắt buộc. Object có field bắt buộc, hoặc list được truy cập theo chỉ số mà thiếu phần tử sẽ bị báo, thì không được null.
- Trong vòng lặp, đường dẫn không có alias đọc từ phần tử, như khi render; `@index`, `@first`… và alias chỉ số không phải dữ liệu.
- Object được phép có field template không dùng.

**Kiểm dữ liệu**: `Engine::validate(&compiled, &data)` (CLI `lint --data`, `POST /v1/lint` kèm `data`, Node `tpl.lint(data)`) báo, không cần render, những gì render sẽ báo: W101 khi thiếu field bắt buộc và W102 khi giá trị sai kiểu (kể cả chuỗi `money` hay `date` không đọc được, ảnh không có `data`/`ref`), E011 ở strict mode. Mỗi thông báo bắt đầu bằng JSON Pointer của giá trị (`/items/2/price: expected a number, found "n/a"`), part của vị trí là `data`. Khác với render, nó kiểm cả tag mà điều kiện sẽ bỏ qua với dữ liệu này.

## 11. Bảng tính (XLSX)
Template `.xlsx` dùng cùng các tag trong text của ô (gõ trong ô, shared string hay inline string đều được). Đầu ra là `.xlsx` (PDF qua LibreOffice; backend Typst không đọc bảng tính).
```
| A                              | B            | C         | D                    | E          |
| Báo cáo doanh số {{ky}}        |              |           |                      |            |
| STT                            | Sản phẩm     | SL        | Đơn giá              | Thành tiền |
| {{#each items}}{{@number}}     | {{ten}}      | {{sl}}    | {{gia}}{{/each}}     | =C3*D3     |
| Tổng cộng                      |              |           |                      | =SUM(E3:E3)|
```
- **Tag đứng một mình trong ô giữ kiểu của giá trị**: số thành ô số (định dạng số của ô được áp dụng, nên định dạng số trong Excel thay vì dùng `| money`), `true`/`false` thành boolean, kết quả tính toán (`{{sl * gia}}`, `{{sum items "thanh_tien"}}`) thành số; text, và mọi thứ formatter đã đổi thành text, thành text. Null hoặc thiếu để ô trống, giữ style. Có text quanh tag (`Tổng: {{n}}`) thì ô là text. Xuống dòng trong giá trị vẫn là xuống dòng.
- **Khối theo hàng**: `{{#each}}`, `{{#if}}` hoặc `{{#unless}}` có tag đóng ở ô khác bao các hàng từ hàng của tag mở đến hàng của tag đóng, tính cả hai hàng (`{{else}}`/`{{else if}}` mở nhánh mới tại hàng của nó). Khối mở và đóng trong cùng một ô là inline: lặp hoặc ẩn text trong ô đó (`{{#each tags as |t|}}{{t}}{{#unless @last}}, {{/unless}}{{/each}}`). Hàng chỉ có tag điều khiển (và ô trống) là hàng đánh dấu và bị bỏ. Một hàng không thể vừa đóng khối này vừa mở khối khác: dùng các hàng riêng. `scope=` và `merge=` không áp dụng (E005).
- **Đánh số lại hàng**: các hàng sau một khối dời xuống (hoặc lên); hàng trống của template giữ chỗ (trong khối thì được lặp). Ô giữ style, hàng giữ chiều cao.
- **Tham chiếu đi theo hàng**: trong công thức của sheet, tham chiếu tới một hàng của khối, từ công thức trong cùng bản sao, trỏ tới hàng của bản sao đó (`=C3*D3` ở mỗi bản sao); từ ngoài khối, một vùng bao các hàng của khối sẽ bao mọi bản sao (`=SUM(E3:E3)` thành `=SUM(E3:E7)`), một ô đơn trỏ tới bản sao đầu, và các hàng sau khối được dời. Shared formula được tách thành công thức riêng cho từng ô. Tham chiếu chỉ tới các hàng mà khối không render (vòng lặp rỗng) thành `#REF!`: giữ một hàng tiêu đề hoặc hàng trống trong vùng cộng nếu vòng lặp có thể rỗng. Ô gộp, định dạng có điều kiện, data validation, hyperlink, auto filter, ngắt trang theo hàng, dimension và vùng chọn dời theo cùng cách (ô gộp trong hàng lặp được lặp theo từng bản sao); vùng in và các defined name khác trỏ vào sheet, cùng table trên sheet, cũng vậy. Công thức mất giá trị cache và workbook yêu cầu Excel/LibreOffice tính lại khi mở (calculation chain bị bỏ).
- Chưa hỗ trợ (E006): ảnh và mã (`{{%…}}`), rich text (`{{~…}}`), `{{pagebreak}}`, sub-template (`{{> …}}`). Chưa xử lý: tag trong header/footer, biểu đồ, comment/note, công thức ở sheet khác trỏ vào sheet được render, công thức của quy tắc định dạng có điều kiện và validation, lặp sheet hoặc cột, và định dạng từng đoạn chữ trong ô có tag (thành text thường với style của ô). Sheet không có tag được chép nguyên byte.
- Lỗi ghi rõ part của sheet và ô (`xl/worksheets/sheet1.xml, cell B5`). Suy luận schema và `validate` đọc sheet như tài liệu.

## 12. Bài trình chiếu (PPTX)
Template `.pptx` dùng cùng các tag trong text của slide (text box, hình, ô bảng) và của ghi chú người trình bày. Đầu ra là `.pptx` (PDF qua LibreOffice; backend Typst không đọc bài trình chiếu).
```
Slide 1   {{title}}                      {{company}} · {{date | date:"DD/MM/YYYY"}}
Slide 2   [ô nhỏ] {{#each products as |p| scope="slide"}}  …  {{/each}}
          {{p.name}}  Giá: {{p.price | money:"VND"}}
          [bảng]  {{#each p.specs as |s|}}{{s.name}} | {{s.value}}{{/each}}
          [ảnh, alt text {{%p.photo}}]
Slide 3   {{#if show_summary scope="slide"}} Tổng kết … {{/if}}
```
- **Text** hoạt động như trong Word: tag bị tách qua nhiều run được gộp vào run đầu (các run chỉ khác ngôn ngữ hay trạng thái kiểm tra chính tả coi như cùng định dạng), vòng lặp và điều kiện trong một đoạn là inline, qua nhiều đoạn của một text box thì lặp hoặc ẩn các đoạn đó, qua các dòng của bảng (`a:tr`) thì lặp dòng. Đoạn chỉ chứa tag điều khiển bị xóa; text box luôn giữ ít nhất một đoạn.
- **`scope="slide"`** trên `#each`, `#if` hoặc `#unless` bao **cả slide**, dù hai tag nằm ở đâu trên slide: vòng lặp cho mỗi phần tử một slide, ngay tại chỗ, điều kiện giữ hoặc xóa slide. Nên đặt hai tag trong một text box nhỏ riêng — box (hoặc đoạn) không còn chữ nào sau khi bỏ tag sẽ bị xóa. Bên trong, tag thấy phần tử như thường (`{{p.name}}`, `{{@index}}`). Mỗi slide một block như vậy, không có `{{else}}`; trái lại là E005, `scope="slide"` trong tài liệu Word hay trên trang ghi chú cũng vậy. Các bản sao giữ layout và quan hệ của slide; ghi chú chỉ ở bản sao đầu (slide bị xóa thì ghi chú bị xóa theo). Ghi chú được render với dữ liệu gốc.
- **Ảnh**: đặt tag ảnh vào alt text của một ảnh (`{{%photo}}`, `{{%qr link}}`) để thay ảnh mẫu; khung giữ kích thước trừ khi có `width`/`height`. Tag ảnh trong text, rich text `{{~…}}` và `{{pagebreak}}` là E001 trên slide; sub-template (`{{> …}}`) không được đọc.
- Chưa xử lý: tag trong slide layout và master, biểu đồ, comment, text của SmartArt. Slide không có tag được chép nguyên từng byte.
