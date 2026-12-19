# Decision records

Settled architecture decisions, one per file. To change one, add a new record that supersedes it; copy [`0000-template.md`](https://github.com/duongbinh2k1/bloomcast/blob/main/docs/adr/0000-template.md) to the next number.

| # | Decision | Status |
|---|---|---|
| [0001](0001-core-in-rust.md) | Write the core in Rust | Accepted |
| [0002](0002-license-apache.md) | Apache-2.0 license, no open-core | Accepted |
| [0003](0003-handlebars-like-syntax.md) | Handlebars-like syntax with `{{ }}` | Accepted (delimiter confirmed on real templates, 2026-12-12) |
| [0004](0004-pdf-converters.md) | No layout engine of our own: pluggable PDF converters, with an in-house Typst fast path | Accepted |
| [0005](0005-own-ooxml-layer.md) | Our own OOXML layer on quick-xml | Accepted |
| [0006](0006-batch-jobs-in-memory.md) | Batch jobs kept in memory, webhooks only to allowed hosts | Accepted (points 5–6 replaced by 0009) |
| [0007](0007-drop-libreoffice.md) | Typst as the only PDF backend; LibreOffice becomes optional, then goes | Proposed |
| [0008](0008-java-binding-jni.md) | Java binding through JNI, one jar for five platforms | Accepted |
| [0009](0009-server-safety-defaults.md) | Server safety defaults: webhook addresses, job memory, random ids, no anonymous store | Accepted |
