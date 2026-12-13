# 03 — Architecture

> Tiếng Việt: [vi/03-architecture.md](vi/03-architecture.md)

## Overview

```mermaid
flowchart TB
  subgraph Clients
    B[In-process bindings<br/>Node · Python · Java · WASM]
    S[bloomcast-server<br/>REST · queue · webhook]
  end
  subgraph Core["bloomcast-core (Rust)"]
    P[Parser / Compiler<br/>IR + cache]
    R[Renderer<br/>fills data]
    L[Linter<br/>errors + JSON Schema]
    F[Formatters<br/>money, dates, VN number→words]
  end
  subgraph Convert["bloomcast-convert (Converter trait)"]
    T[Typst<br/>safe subset, fast]
    LO[LibreOffice / Gotenberg<br/>fallback]
    G[Graph / Aspose<br/>plugin]
  end
  B --> Core
  S --> Core
  Core -->|DOCX/XLSX/PPTX| Convert
  Convert --> PDF[PDF / PDF/A]
```

## Layers

### 1. bloomcast-core (Rust, no network I/O)
- **Parser/Compiler**: unzip OOXML, normalize runs, find tags, build the tag tree, determine the scope of each block → **IR**. The IR is serialized/cached by template hash.
- **Renderer**: takes IR + JSON data → rewrites XML parts → zips into DOCX. Streaming, no full DOM.
- **Linter**: checks tags (open/close, formatter names, syntax), detects Word features outside the safe subset, generates the **JSON Schema** of the data.
- **Formatters**: a registry of formatting functions, with a `vi-VN` set by default; users can register more.

Requirements: no side effects, no file/network reads (images are passed in as bytes or through a host-provided callback). Must compile to `wasm32`.

### 2. Bindings
| Binding | Tooling | Notes |
|---|---|---|
| Node | napi-rs | npm package with prebuilt binaries |
| Python | PyO3 + maturin | Wheels for the main platforms |
| WASM | wasm-bindgen | Browser (client-side preview), and Java via a pure-Java WASM runtime (e.g. Chicory) |
| CLI | clap | For tests and scripts |

Bindings only output Office files. For PDF → call the server or run a converter yourself.

### 3. bloomcast-convert
The `Converter` trait + backends (details in `06-converters.md`). The router decides from the linter report: template within the safe subset → Typst; otherwise → LibreOffice.

### 4. bloomcast-server (Rust + axum)
- REST API (see `07-api.md`): render, lint, schema, versioned template management.
- Batch jobs in memory (one instance), webhook on completion to allowed hosts (ADR-0007); a shared queue can come later.
- Template storage: filesystem/S3 (`TemplateStore` trait).
- IR cache, result cache by hash(template_version, data, output).
- Calls Gotenberg over HTTP for the LibreOffice backend.

## Request flow

```mermaid
sequenceDiagram
  participant C as Client
  participant Core
  participant Conv as Converter
  C->>Core: compile(template) (once, cached)
  Core-->>C: IR + lint report + schema
  C->>Core: render(IR, data)
  Core->>Core: validate(data, schema)
  Core-->>C: DOCX
  opt output = PDF
    C->>Conv: convert(DOCX, hint from lint report)
    Conv-->>C: PDF
  end
```

## Repo layout

```
bloomcast/
├─ Cargo.toml                 (workspace)
├─ crates/
│  ├─ core/                   parser, ir, renderer, linter, schema, formatters
│  ├─ ooxml/                  low-level OOXML read/write (zip, quick-xml, relationships)
│  ├─ convert/                Converter trait + typst (own, ADR-0006), libreoffice, graph
│  ├─ server/                 axum API, queue, storage
│  └─ cli/
├─ bindings/
│  ├─ node/  python/  wasm/
├─ fixtures/                  template + data + expected (golden) output
├─ docs/
└─ docker/                    compose: server + gotenberg
```

## Technology
| Task | Crate/tool (planned) |
|---|---|
| Zip | `zip` |
| Streaming XML | `quick-xml` |
| JSON / schema | `serde_json`, `schemars` or our own JSON Schema generation; validation with `jsonschema` |
| Tag syntax parser | `winnow` or `chumsky` (or hand-written) |
| Server | `axum`, `tokio`, `tower` |
| PDF fast path | Our own DOCX → DocModel → Typst on bloomcast's `ooxml` crate, calling `typst` + `typst-pdf` directly (ADR-0006). office2pdf code as reference |
| PDF fallback | Gotenberg 8 (`gotenberg/gotenberg`) over HTTP (`reqwest`) |
| Image tests | render PDF → PNG (`pdfium`/`mupdf`), compare with a difference threshold |

## Safety limits (templates are untrusted input)
Proposed defaults, configurable; exceeding a limit → a clear error, never a panic.

| Limit | Default | Reason |
|---|---|---|
| Template file size | 20 MB | Block oversized uploads |
| Total uncompressed size | 200 MB, max compression ratio 100:1 | Zip bomb |
| Zip entry count | 2,000 | Many-file zip bomb |
| Entry paths | Reject `..` and absolute paths | Zip slip |
| XML | No DTD/external entities (quick-xml does not resolve external entities; reject `<!DOCTYPE`) | XXE, billion laughs |
| Block nesting depth | 32 | Parser stack overflow |
| Total iterations during render | 1,000,000 nodes | Abnormally large data |
| Render time | Timeout in the server (not in core) | DoS |

## Performance principles
1. Compile once, render many times (IR cache).
2. Streaming XML, never hold the whole DOM.
3. The PDF step is the bottleneck → prefer the fast path, pool LibreOffice, scale horizontally, queue.
4. Cache results by input hash.
