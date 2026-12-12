# ADR-0001: Viết lõi bằng Rust

> English (bản gốc): [../../adr/0001-core-in-rust.md](../../adr/0001-core-in-rust.md)

- Trạng thái: Chấp nhận
- Ngày: 2026-12-12

## Bối cảnh
Cần một engine dùng chung cho Node, Python, Java, browser và server; ổn định bộ nhớ khi batch lớn. Nút cổ chai hiệu năng thực tế là bước PDF, không phải bước điền dữ liệu — nên tiêu chí chính là **tính di động** chứ không phải tốc độ thô.

## Các lựa chọn
- Rust: WASM tốt, binding tốt (napi-rs, PyO3), không GC. Khó học, ít người đóng góp.
- Go: dễ, nhưng WASM nặng và binding (cgo) kém.
- Java/Kotlin: chỉ hệ JVM; đã có poi-tl mạnh.
- TypeScript: nhanh làm, nhưng ngôn ngữ khác phải gọi qua service.

## Quyết định
Lõi và server viết bằng Rust. Cho phép prototype cú pháp bằng TS nếu cần kiểm chứng nhanh, nhưng code chính thức là Rust.

## Hệ quả
- Một engine → kết quả giống nhau mọi ngôn ngữ.
- Cần đầu tư CI build prebuilt binary nhiều nền tảng.
- Cần docs đóng góp tốt để bù độ khó.
