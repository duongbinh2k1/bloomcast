# 0008 — Java binding through JNI

- Status: Accepted
- Date: 2026-12-16

## Context
Banks, insurers and government offices that would use Bloomcast mostly run Java, often Spring Boot on RHEL with Java 8 to 21. The roadmap planned a REST client first and a WASM build through a pure-Java runtime (Chicory, now Endive) later. A REST client needs the server running next to the application; the WASM route keeps everything in the JVM but its fast mode (AOT to JVM bytecode) is still experimental, and its interpreter is far slower than native code. Node and Python already get the native engine in process (napi-rs, PyO3).

## Decision
1. **JNI, native code in process**, in the crate `bindings/java` (cdylib, crate `jni`) with the same API as the Node and Python bindings: `Engine` (locale, strict, comments, delimiters) → `compile`/`lint` → `Template.render`/`renderWithReport`/`lint`/`schema`, errors as `BloomcastException` with `code` and `diagnostics`.
2. **No pointers across the boundary.** Engines and compiled templates sit in a table in the native library; Java holds their ids. A closed or unknown id is an `IllegalStateException`, never a dangling pointer, and closing twice does nothing. `close()` frees one at once; an unreachable one is freed by a phantom reference watched by a daemon thread (`java.lang.ref.Cleaner` needs Java 9). Every entry point catches panics and throws them as Java exceptions, so a bug cannot crash the JVM.
3. **No Java dependencies.** Data goes in as JSON text, UTF-8 bytes or a `Map` (written by the binding, with `BigDecimal`, `byte[]` and `java.time` values handled as in Python); reports come back as JSON text read by a small parser in the binding. The jar targets Java 8.
4. **One jar, five platforms.** It carries the native library for linux x86_64/aarch64 (built against glibc 2.17, for RHEL 7 and later), macOS x86_64/aarch64 and Windows x86_64; the loader extracts the one it needs to a temporary file and loads it, or loads the file named by `-Dbloomcast.library.path`.

## Consequences
- Java users render in process at native speed, with no server to run, but must use one of the five platforms (no musl/Alpine yet) and accept native memory outside `-Xmx`.
- A render holds no JVM lock but pins a virtual thread while it runs; applications on virtual threads should bound concurrent renders (a pool or a semaphore).
- GraalVM native image is not supported in the first version (it needs JNI configuration). A Spring Boot starter and publishing to Maven Central (which needs a Sonatype namespace) come later.
- A REST client is still useful for PDF output, which needs the converters of the server; the WASM route is no longer planned.
