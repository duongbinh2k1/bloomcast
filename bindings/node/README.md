# @bloomcast/node

Fill JSON data into Word, Excel and PowerPoint templates (DOCX, XLSX, PPTX), keeping their formatting. Native bindings to [Bloomcast](https://github.com/duongbinh2k1/bloomcast), written in Rust.

```sh
npm install @bloomcast/node@next
```

```js
const { readFileSync, writeFileSync } = require("node:fs");
const { Engine } = require("@bloomcast/node");

const engine = new Engine({ locale: "en-US" });
const template = engine.compile(readFileSync("invoice.docx"));
writeFileSync("out.docx", template.render({ customer: { name: "Lan Pham" }, items: [] }));
```

Prebuilt for Linux (glibc and musl, x64 and arm64), macOS (x64 and arm64) and Windows x64; Node 22 or later. Template syntax, the full API and PDF output are in the [documentation](https://duongbinh2k1.github.io/bloomcast/), and you can try templates in the browser on the [playground](https://duongbinh2k1.github.io/bloomcast/en/demo).

Pre-release: the API may still change before 0.1.0. Apache-2.0.
