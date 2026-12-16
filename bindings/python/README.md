# bloomcast

Fill JSON data into Word, Excel and PowerPoint templates (DOCX, XLSX, PPTX), keeping their formatting. Python bindings to [Bloomcast](https://github.com/duongbinh2k1/bloomcast), written in Rust.

```sh
pip install --pre bloomcast
```

```python
import bloomcast

engine = bloomcast.Engine(locale="en-US")
template = engine.compile(open("invoice.docx", "rb").read())   # compile once
docx = template.render({"customer": {"name": "Lan Pham"}, "items": []})  # render many times
open("out.docx", "wb").write(docx)
```

- Templates use `{{ }}` tags typed in Word, Excel or PowerPoint: fields, loops, conditions, formatters (`money`, `date`, `words`), pictures, QR codes and barcodes.
- Data may also hold `bytes` (images), `Decimal` (exact amounts) and `date`/`datetime`.
- Rendering releases the GIL: one compiled template renders from several threads at once.
- Errors raise `bloomcast.BloomcastError` with `code` and `diagnostics`; `template.lint(data)` checks data without rendering and `template.schema()` gives the JSON Schema of the data.

One abi3 wheel per platform for CPython 3.10+: Linux x86_64/aarch64, macOS x86_64/arm64, Windows x64. The template syntax, the full API and PDF output are in the [documentation](https://duongbinh2k1.github.io/bloomcast/); try templates in the browser on the [playground](https://duongbinh2k1.github.io/bloomcast/en/demo).

Pre-release: the API may still change before 0.1.0. Apache-2.0.
