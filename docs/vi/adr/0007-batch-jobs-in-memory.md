# ADR-0007: Job hàng loạt giữ trong bộ nhớ, webhook chỉ tới host được phép

> English (bản gốc): [../../adr/0007-batch-jobs-in-memory.md](../../adr/0007-batch-jobs-in-memory.md)

- Trạng thái: Chấp nhận
- Ngày: 2026-12-13

## Bối cảnh
`docs/07-api.md` đã dự kiến `POST /v1/jobs`: một template, nhiều mục dữ liệu, kết quả lấy sau hoặc báo qua webhook. Cần chốt: job và kết quả nằm ở đâu, job chia server với các lệnh render đồng bộ thế nào, và gọi một URL do client chọn ra sao mà không để server bị dùng để chạm tới host nội bộ (SSRF).

## Quyết định
1. **Trong bộ nhớ, một tiến trình.** Job, template đã biên dịch và kết quả nằm trong tiến trình server tới khi hết hạn (`BLOOMCAST_JOB_TTL_SECS` sau khi job xong). Khởi động lại là mất; client cần bền vững thì gửi lại. Giới hạn: số mục mỗi job (`BLOOMCAST_JOB_MAX_ITEMS`) và số job giữ cùng lúc (`BLOOMCAST_JOB_MAX`, quá thì 429). Không dịch vụ hàng đợi, không cơ sở dữ liệu.
2. **Biên dịch một lần, kiểm tra trước khi nhận.** Template được tải và biên dịch ngay khi trả lời request, nên lỗi template, engine sai hay webhook sai trả về 4xx/422 ngay; `202` nghĩa là chỉ còn dữ liệu hoặc bước chuyển đổi có thể lỗi, từng mục một.
3. **Dùng chung quyền render.** Các mục trong một job chạy lần lượt và lấy cùng quyền render với `/v1/render`, nên một lô không chiếm quá phần của mình. Mỗi mục có giới hạn thời gian của request.
4. **Kết quả:** `GET /v1/jobs/{id}` (trạng thái từng mục), `/items/{n}` (một file), `/result` (ZIP các file thành công kèm `job.json`), `DELETE` (hủy hoặc xóa).
5. **Webhook** gửi trạng thái cuối của job dạng JSON. Mặc định tắt cho tới khi `BLOOMCAST_WEBHOOK_HOSTS` liệt kê host được phép (`*` là mọi host); không đi theo chuyển hướng; `BLOOMCAST_WEBHOOK_SECRET` thêm `X-Bloomcast-Signature: sha256=<HMAC-SHA256 của body>`. Thử tối đa ba lần.
6. Mã job dài 128 bit từ hàm băm có khóa (SipHash khóa ngẫu nhiên của std): khi tắt API key, mã job là thứ duy nhất bảo vệ file của job.

## Hệ quả
- Dễ vận hành (một binary, không Redis), nhưng chỉ một instance: sau load balancer cần định tuyến dính, và bộ nhớ giới hạn cỡ lô (kết quả của một job `BLOOMCAST_JOB_MAX_ITEMS` PDF phải vừa RAM).
- Kho bền vững hay dùng chung (đĩa, S3, Redis) có thể thêm sau, giữ nguyên các route, bằng một ADR mới.
