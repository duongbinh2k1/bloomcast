# ADR-0001: Write the core in Rust

> Tiếng Việt: [../vi/adr/0001-core-in-rust.md](../vi/adr/0001-core-in-rust.md)

- Status: Accepted
- Date: 2026-12-12

## Context
We need one engine shared by Node, Python, Java, the browser and the server, with stable memory use under large batches. The real performance bottleneck is the PDF step, not data filling — so the main criterion is **portability**, not raw speed.

## Options
- Rust: good WASM, good bindings (napi-rs, PyO3), no GC. Hard to learn, fewer contributors.
- Go: easy, but heavy WASM and poor bindings (cgo).
- Java/Kotlin: JVM only; poi-tl is already strong there.
- TypeScript: fast to build, but other languages must go through a service.

## Decision
The core and the server are written in Rust. Syntax may be prototyped in TS if quick validation is needed, but production code is Rust.

## Consequences
- One engine → identical results in every language.
- Investment needed in CI building prebuilt binaries for many platforms.
- Good contributor docs are needed to offset the difficulty.
