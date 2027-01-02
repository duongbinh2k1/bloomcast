# Changelog

All notable changes to this project. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed
- Java binding: built on `jni` 0.22; the Java API is the same. Exceptions are still looked up through the class loader of the library, not the thread's, which a new test covers.

## [0.1.0-alpha.7] — 2027-01-02

### Security
- Server: refuses to start with `BLOOMCAST_TEMPLATE_DIR` set and no `BLOOMCAST_API_KEY` unless `BLOOMCAST_ALLOW_ANONYMOUS=1`; `docker/compose.yaml` now listens on `127.0.0.1:8080` and sets that flag for local use.
- Server: job webhooks resolve the host before each attempt and refuse loopback, private, link-local and unique-local addresses (unless the address is listed as an IP literal or the allowlist is `*`), send to the checked addresses only (no DNS rebinding), never use a proxy, and check the port: `BLOOMCAST_WEBHOOK_HOSTS` takes `host`, `host:port`, IP literals or `*` (no port = 80/443). Job status shows `webhook.error`.
- Server: job ids are 128 bits from the OS random source; `Config`'s `Debug` output redacts the API key and webhook secret.
- Server: `BLOOMCAST_JOB_MAX_BYTES` (default 1 GiB) bounds job results kept in memory: new jobs get `429 JOBS_MEMORY_FULL` at the limit, and an item that would pass it fails with that code.

### Project
- The six crates are on crates.io from 0.1.0-alpha.6; the release workflow publishes them on each tag by trusted publishing (job `crates-io`), like PyPI and npm.

### Added
- Typst backend, DOCX: floating tables (`w:tblpPr`) are laid out (they sent the document to LibreOffice) like frames: text beside a table at the side of the column, or above and below one that leaves it no room, which breaks across pages; page positions are followed at the start of a page (letterheads), at the bottom margin (cover pages) and in headers and footers. On the Apache POI corpus DOCX goes from 102 to 105 of 113 printed with Typst. Centres and right edges measured from the page are right when its left and right margins differ.
- Typst backend, DOCX: text wraps around floating pictures, shapes, frames and tables by one rule: beside them where at least an inch is left and `wrapText` (left, right, largest) allows it, above and below them otherwise. Pictures with room for text on both sides fall back (`text-wrap`) instead of being laid out with text on one side.
- Typst backend, DOCX: shapes, groups and text boxes are drawn (they sent the document to LibreOffice), by the presentation renderer with the document theme, the text of text boxes laid out as the document's own; legacy VML rectangles, ovals, lines, text boxes and horizontal rules are read as the DrawingML they stand for, and floating VML pictures are placed. Text in any shape (slides and sheets too) sits in its geometry's text rectangle. Table cells keep their grid column, so rows starting late or ending early and merges that do not line up no longer break the layout. On the Apache POI corpus DOCX goes from 97 to 102 of 113 printed with Typst; VML groups, freeforms and WordArt still fall back (`shapes`).
- The Typst backend draws scatter and radar charts, groups on a secondary value axis, and 3-D columns, bars and pies (as Office draws them with right-angled axes: boxes in an oblique projection, a tilted pie on its wall); exploded pie slices and axes crossing where the chart says. These documents no longer fall back to LibreOffice; on the Apache POI corpus 8 more files print through Typst, none fewer. Bubble, stock and surface charts, 3-D lines and areas and perspective 3-D views, log scales and data tables still do (`charts`).
- Typst backend, XLSX: formatted tables (Insert → Table) print with their table style (they sent the workbook to LibreOffice): the workbook's own styles and Excel's 60 built-in ones, with header and total rows, banded rows and columns, first and last column; a cell's own fill, font and borders stay over the style. On the Apache POI corpus 23 more workbooks print through Typst (270 of 353).
- Typst backend, XLSX: pictures, shapes, groups and connectors on a sheet are drawn (they sent the workbook to LibreOffice), through the presentation renderer, stretched to their anchors; objects not printed are left out; absolute anchors are placed among the cells. 21 more workbooks of the Apache POI corpus print with Typst (207 → 228).
- Typst backend, PPTX (and sheets): every preset shape of ECMA-376 (187) and custom geometries (`a:custGeom`) are drawn from their guide formulas, adjust values and paths (`drawingml/geometry/`); only rectangles, ellipses, lines and 12 polygons were drawn before. The definitions ship compact and deflated (24 KB).
- Typst backend, XLSX: row and column headings print when the sheet asks for them (they sent the workbook to LibreOffice), with room left for them by page breaks and fit-to-page; headers and footers print the date and time (`&D`, `&T`) and the file name (`&F`, `document.xlsx` as on the LibreOffice path). Fourteen more workbooks of the Apache POI corpus print with Typst (XLSX 280 → 294 of 325); only pictures in headers still fall back (`header-fields`).
- Typst backend, XLSX formulas: Excel's array rules. Array formulas (`{=…}` and Excel 365 spills) are computed once and spread over their cells (a single-cell one was computed as an ordinary formula and could be wrong); functions given an array where they take a value are called per element (`SUM(COUNTIFS(A:A,{"a","b"}))`); `SUMPRODUCT` sees its arguments as arrays in any formula (`SUMPRODUCT(LEN(A1:A9))`); `XLOOKUP` returns a row or column of results, and its binary search modes search as Excel does. Intersections (`B2:D3 C1:C9`, `#NULL!`), names of one sheet (`Defines!Rate`), `#NAME?` for names the workbook does not define; `TRANSPOSE`, `MMULT`, `MINVERSE`, `MDETERM`, `SUMSQ`, `SUMX2MY2`, `SUMX2PY2`, `SUMXMY2`, `DELTA` (180 functions). Five more workbooks of the Apache POI corpus print with Typst (workbooks held back by formulas 21 → 16); the 25,830 formulas computed agree with Excel's stored values but `TODAY`/`NOW` and some `TEXT` formats. A heavily computed workbook evaluates ~25% faster (cells looked up once).
- Typst backend, XLSX formulas: table references (`Sales[Qty]`, `[@Qty]`, `Sales[[#Totals],[Qty]:[Price]]`, a table's name alone), 3-D ranges (`Jan:Mar!B2`), whole-row ranges (`2:3`), unions (`(A1,C1:C4)`), array constants (`{1,2;3,4}`), `INDIRECT` and `OFFSET`, and arrays computed cell by cell inside functions (`SUMPRODUCT((A1:A9="x")*B1:B9)`). About 100 more functions (171 in all): trigonometry, logarithms and factorials; `STDEV`/`VAR` and their variants, `LARGE`/`SMALL`, `RANK`, `MODE`, `AVERAGEIFS`/`MAXIFS`/`MINIFS`; `FIND`, `SEARCH`, `SUBSTITUTE`, `REPLACE`, `CHAR`/`CODE`; `TODAY`/`NOW` (the PDF's creation time when given, else now, UTC), `EDATE`, `EOMONTH`, `WORKDAY`, `NETWORKDAYS`, `DATEDIF`, `DAYS360`, `TIME`, `WEEKNUM`; `XLOOKUP`, `XMATCH`, `LOOKUP`, `ADDRESS`, `ROWS`/`COLUMNS`; `PMT`, `PV`, `FV`, `NPER`, `NPV`, `IRR`, `RATE`. 18 more workbooks of the Apache POI corpus print with Typst (228 → 246); workbooks held back by formulas went from 53 to 21. The 25,207 formulas the corpus computes agree with the values Excel stored, except `TODAY`/`NOW` and some `TEXT` formats.

### Changed
- `bloomcast_typst::typst_source` and `subset_gaps` take `&Arc<FontSet>`, as `convert` does.
- Typst backend, XLSX: rows are fitted to their text before layout, so every table is cut into pages ahead; large workbooks (over 20,000 printed cells) are laid out on several threads and get an untagged PDF: a 3,826-page sheet went from 74 s and 165 MB to ~10.3 s and 5 MB (LibreOffice ~6.5 s). Rows never break across pages, as in Excel; rows whose text cannot grow keep their stored height without Typst measuring them. Cells may hold 64 MiB of text in all.
- Server: stored templates record their `kind` (`document`/`spreadsheet`/`presentation`) in version metadata; `GET /v1/templates/{id}/file` uses it (or the package's main part for older versions) for the content type and extension.
- Server: rendering, linting or getting the schema of a stored template reads only that version's metadata while its compiled template is cached; the template file is read on a cache miss only.
- Typst backend, XLSX: pages planned ahead are numbered before layout, so a workbook with page numbers in headers or footers is laid out once instead of twice.
- W201 for `formulas` names the first few reasons (functions, references to other workbooks, arrays where one value is expected, formulas that cannot be read); `bloomcast_typst::xlsx_formula_problems` and `Gap::detail` carry them.
- Typst backend, XLSX formulas: a range where one value is expected takes the cell in the formula's row or column (implicit intersection), and a range or array that would spill several values sends the workbook to LibreOffice instead of printing `#VALUE!`.

### Fixed
- Typst backend, DOCX: headers and footers taller than their margin no longer run into the text. Their height is measured (wrapped lines, tables, pictures) instead of taken as one line per paragraph; a taller first-page header or footer moves the text of that page only; one the document never shows (first-page without `w:titlePg`, even-page without `w:evenAndOddHeaders`) takes no room; a negative `w:top` or `w:bottom` keeps the margin as it is.
- Typst backend: with Arial Narrow installed beside Arial, line heights and text widths are taken from Arial, not from its narrow face.
- XLSX number formats in the Typst backend now show as Excel does: elapsed times with plain runs of the same unit (`[h] h`), minutes after seconds, negative elapsed times; the minus sign in sections with a condition (`[>-10]`); lower-case `a/p`; commas before the first digit and scaling commas after the fraction (`0.#,`); `?` padding with grouping; scientific formats with literals between the parts, lower-case `e`, grouping in the mantissa and engineering exponents for every multi-digit mantissa; sections without placeholders. ISO dates in `t="d"` cells (Strict workbooks) are read as dates instead of falling back to LibreOffice. `sheet/numfmt.rs` is split into `numfmt/{parse,digits,date}.rs`.
- Typst backend, XLSX formulas: `SUBTOTAL` leaves out cells holding another subtotal and rows a filter hides (every hidden row for 101–111), and takes `STDEV`/`VAR` codes; `YEAR`, `MONTH` and `DAY` of serial 0 are 1900, 1 and 0, as in Excel; `TEXT` of TRUE is "TRUE"; names that read as a column (`aaa`) and `Sheet!#REF!` are read; defined names that refer to each other no longer overflow the stack, and formulas chained deeply grow the stack on the heap (at most 2,000 levels).
- Typst backend, PPTX: a fill or background a shape takes from the theme (`fillRef`/`bgRef`) with a picture read the picture from the slide's relationships instead of the theme's, so the deck fell back; a duotone picture fill is painted its middle colour (`picture-effects`). A picture missing from the package is left out (`missing-pictures`) rather than sending the deck to LibreOffice, which cannot show it either.
- Typst backend, PPTX: gradients whose stops do not reach 0% or 100% failed to typeset; the end colours are now held to the edges, as PowerPoint draws them.
- Typst backend, XLSX: a shared string repeated in many cells was copied into each, so a shared-strings bomb ran for minutes; it is now refused.
- Typst backend: package errors said "DOCX package" for XLSX and PPTX too.
- Typst backend, XLSX: text in a row that keeps its height is aligned as its format says (bottom by default); it was centred.
- Typst backend, XLSX: pages that print nothing are left out, as Excel and LibreOffice leave them out; a mostly empty sheet printed 953 pages instead of 388.
- Typst backend, XLSX: a row sized to its text is as tall on every page of a sheet too wide for one page, as in Excel; each page sized it from its own columns, so a row of short values beside a long wrapped one printed short. Rows are now fitted before layout, leaving merged cells out as Excel's AutoFit does.
- Playground: the JSON box scrolls as one frame; its own horizontal scrollbar floated over the last lines.
- Core: a tag with tens of thousands of nested parentheses, `not`s or chained operators overflowed the stack and aborted the process (server included); a tag now holds at most 256 operators and 32 nested parentheses (E001).
- Core: loops are limited to 1,000,000 items a part, nested loops counted each time (E007), as the design said; loops one inside another over the same list could multiply the work without bound.
- Core: a spreadsheet or presentation template without tags was taken for a Word document (`CompiledTemplate::is_spreadsheet`), so the server sent it as DOCX to the PDF backends; `CompiledTemplate::kind` now records what it is at compile time.
- Server: a request that timed out gave back its render permit while its render went on, so slow requests could run past the concurrency limit; the work now keeps the permit until it ends. The Typst backend likewise holds its own permit until layout ends.
- Typst backend, XLSX: a large workbook took every CPU for each conversion; the server's conversions running at once now share them (`Options::threads`).

## [0.1.0-alpha.6] — 2026-12-18

### Added
- The Typst backend draws charts in all three formats: column, bar, line, area, pie and doughnut charts (clustered, stacked and 100% stacked), with titles, legends, axes on an Excel-like automatic scale, gridlines, number formats, data labels and theme colours. Slides, documents (in line or anchored) and sheets (two-cell and one-cell anchors, cut at column page breaks) place the chart in its frame; on a sheet the series read the computed cells rather than the stale cache. `engine=auto` now keeps these documents on Typst; 3-D, scatter, radar, stock and other kinds still fall back to LibreOffice (`charts`).

### Changed
- The server uses mimalloc instead of glibc's allocator: glibc kept the memory of large PDFs for good (1.8 GB after a benchmark run), mimalloc returns it as work continues (1.0 GB, or 340 MB with `MIMALLOC_PURGE_DELAY=0`), and PDFs are 10–35% faster (testing.md §Benchmarks).

### Docs
- Every language is documented with its install line: the API guide opens with a table of the five (Rust, Node, Python, Java, browser WASM) and gains a Rust section; the quickstart lists the Java jar; the README shows the same render in Node, Python, Java and Rust. The Python package (PyPI page) and the Java binding get their own README.

## [0.1.0-alpha.5] — 2026-12-16

### Project
- `@bloomcast/node` goes to npm: one package holding the native module for Linux (glibc and musl, x64 and arm64), macOS (x64 and arm64) and Windows x64; `npm install @bloomcast/node@next`. The release workflow publishes it by trusted publishing once the first version is on npm.
- The Java jar is attached to the GitHub release.
- Workflows run with a read-only token by default; the docs site builds with Vite 6.4.6 (VitePress 1.6 pins Vite 5, whose dev server had advisories).

### Added
- The Typst backend prints spreadsheets: `bloomcast_typst::convert_xlsx` lays out a rendered XLSX as Excel pages (print area or used range, scale and fit-to-page, column groups across pages, manual breaks, repeated title rows, hidden rows and columns, fills, borders, alignment, wrap and overflow, fonts, number formats, `cellIs`/`expression` conditional formats, headers and footers). Formulas are computed in the backend (about 80 functions), as rendering drops their cached results. `engine=auto` now converts XLSX with Typst and falls back to LibreOffice for charts, pictures, unknown functions and the other features listed in the PDF guide; `/v1/lint` reports them as W201 (ADR 0007 step 3).
- The Typst backend prints presentations: `bloomcast_typst::convert_pptx` lays each visible slide out at its size, with backgrounds, master and layout shapes, placeholders inheriting position and text styles, bullets and numbering, fonts and theme colours, simple preset shapes with fills and outlines, pictures (cropped, rotated), groups and tables with their table styles. `engine=auto` now converts PPTX with Typst too, falling back to LibreOffice for charts, SmartArt, other shapes, vertical text and embedded objects; `/v1/lint` reports them as W201. With that, every format has an in-process PDF path (ADR 0007 step 3 done).
- Java binding (`bindings/java`, JNI, ADR 0008): `Engine`, `Template.render`/`renderWithReport`/`lint`/`schema`, `BloomcastException` with code and diagnostics, as in Node and Python. Java 8 or later, no dependencies; data as JSON text, bytes or a `Map` (with `BigDecimal`, `byte[]` and `java.time` values). One jar carries the native library for linux x86_64/aarch64 (glibc 2.17+), macOS x86_64/aarch64 and Windows x86_64; it is attached to each release. Templates render from many threads at once; native panics become Java exceptions.

### Docs
- Playground page on the docs site (`/en/demo`, `/vi/demo`): a template, its JSON and the filled document side by side, re-rendered in the browser by the WASM build as the data changes, for Word, Excel and PowerPoint templates (samples: an invoice, a delivery note with QR and barcodes, a sales report with formulas, a project deck with one slide per workstream), in the page's language, which also sets how numbers, money and dates print; any `.docx`, `.xlsx` or `.pptx` can be opened. Spreadsheets show as a cell grid with their formulas computed, decks as slides. In the dark theme the sheets turn dark too. It replaces the standalone `bindings/wasm/demo/` page.

### Fixed
- The Node prebuild for macOS x64, cross-built on an arm64 runner, was named `bloomcast.darwin-arm64.node` and clashed with the arm64 one, so `0.1.0-alpha.4` shipped no macOS x64 build. Prebuilds are now named after their target.
- `/v1/lint` places a W201 warning on the package's main part (`xl/workbook.xml`, `ppt/presentation.xml`), not always on `word/document.xml`.

## [0.1.0-alpha.4] — 2026-12-14

First pre-release. The tags `v0.1.0-alpha.1` to `v0.1.0-alpha.3` were never released: their release builds failed (macOS runners GitHub no longer offers, the arm64 musl Node build, the checksum step).

DOCX, XLSX and PPTX templates filled from JSON, output as the same format or PDF. The API may still change before 0.1.0.

### Project
- Published as `0.1.0-alpha.4`: the Python package `bloomcast` (`0.1.0a4`) on PyPI, and the CLI and server archives, Node prebuilds and server image with the GitHub release. The crates (`bloomcast-ooxml`, `-core`, `-convert`, `-typst`, `-cli`, `-server`) are ready for crates.io and follow later; the Node package is not on npm yet.
- Named **Bloomcast** (crates `bloomcast-*`, CLI `bloomcast`, npm `@bloomcast/node`, PyPI `bloomcast`, `BLOOMCAST_*` variables, `X-Bloomcast-*` headers), with a logo in `docs/assets/`.
- Documentation reorganized: guides in `docs/en/` and `docs/vi/`, `docs/ROADMAP.md`, decision records in `docs/adr/`; `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md` and issue/PR templates.
- Install paths: release archives `bloomcast_<tag>_<os>_<arch>` with the CLI and the server, signed `SHA256SUMS`, `install.sh`; Python wheels and Node prebuilds attached to each release; server and Gotenberg images on ghcr.io, which `docker/compose.yaml` pulls by default.

### Template syntax (`docs/en/guide/templates.md`)
- Variables with paths (`{{customer.name}}`, `{{items[0].name}}`), `??` fallback, comments, `\{{` escape.
- Loops `{{#each}}` with `{{else}}`, aliases (`as |item i|`), `@index`/`@number`/`@first`/`@last`/`@length`; scope found automatically (inline, paragraph, table row, rows) or set with `scope=`.
- `{{pagebreak}}`: a page break where the tag stands, in loops and conditions too.
- `scope="section"` on `#each`/`#if`/`#unless`: repeats or hides whole sections (page size, orientation, headers per copy).
- Conditions `{{#if}}` / `{{else if}}` / `{{else}}` / `{{#unless}}`, comparisons and `and`/`or`/`not`.
- Formatters: `number`, `money`, `date`, Vietnamese `words`, `upper`/`lower`/`title`/`trim`/`truncate`, `default`, `checkbox`; locales vi-VN and en-US; host formatters (Rust API).
- Images `{{%name}}` in text or by swapping a sample picture through its alt text; PNG/JPEG/GIF/BMP.
- Spreadsheet templates (XLSX): the same tags in cells; a tag alone keeps the value's type (numbers stay numbers); row loops and conditions (a block covers the rows from its opening to its closing tag, marker rows removed); rows renumbered with formulas, merged cells, conditional formats, validations, page breaks, print areas, defined names and tables following them (`SUM` ranges grow with the loop); shared formulas expanded, calculation chain removed and recalculation on opening. Server returns `.xlsx` and converts to PDF through LibreOffice. Fixture `spreadsheet-report`.
- Presentation templates (PPTX): the same tags in slide text, speaker notes and table cells (row loops), pictures swapped through their alt text; `scope="slide"` on `#each`/`#if`/`#unless` repeats a whole slide per item, in place, or keeps/removes it (the tags' own box is removed); image tags in text, rich text and page breaks are E001 on slides. Server returns `.pptx` and converts to PDF through LibreOffice. Fixture `presentation-slides`.
- Limited arithmetic: `{{qty * price}}`, `+ - * / %` with parentheses on exact decimals (`0.1 + 0.2` is `0.3`), and `sum`/`count`/`min`/`max`/`avg` over a list or a field of its items; results go through formatters and conditions; bad operands are W102 and print nothing; the schema asks for numbers. Fixture `arithmetic`.
- QR codes `{{%qr x level="H"}}` and Code 128 barcodes `{{%barcode x}}` drawn from the value's text as PNG pictures (in text or swapping a sample picture, with sizes); encoders written in-house, no new dependency. Fixture `qr-barcode`.
- Rich text `{{~name}}`: an HTML value (bold, italic, underline, strike, links, lists, `h1`–`h3`, basic tables) as runs inside a sentence, or as paragraphs, lists and tables replacing a paragraph that holds only the tag, keeping the template's run and paragraph formatting; only `http(s):`/`mailto:` links. Fixture `rich-text`, fuzz target `render_rich_text`.
- Headers and footers.

### Templates
- Sub-templates `{{> name}}`: the body of another template inserted at compile time, in the data scope of the tag (loops included), nested up to 8 levels; E012 for their problems. `Options::with_partials`, CLI `--partials DIR` (default: the template's folder), server: stored templates by id, recompiled when one changes. Fixture `sub-templates`.
- Vertical cell merges in row loops: `{{#each items merge="field"}}` merges the cells showing the field over consecutive rows with the same value (`w:vMerge`, cell properties kept); E005 when misused. Fixture `table-vertical-merge`.

### Fidelity
- Measured against office2pdf 0.11.1 on real templates with Word PDFs: Bloomcast's Typst backend scores higher on layout and line breaks (`docs/en/testing.md`).
- Typst backend: lines break one at a time as in Word (`linebreaks: "simple"`), words with a slash inside stay whole, the pen after wrapped text before a tab is measured right, and a paragraph's last line of tabs keeps its height.
- Typst backend: tables wider than their column keep a right or centre alignment (running past the left margin as in Word); row minimum heights (`w:trHeight`) are kept; widow control is on unless turned off, as Word and LibreOffice lay it out.
- Typst backend: a centred or right-aligned paragraph keeps its first-line indent (Typst only indents start-aligned text), so date and signature blocks sit in the right half as in Word; the empty rest of a paragraph after a page or column break takes no line (measured against Word 2016 PDFs; the old note said otherwise).
- `bloomcast-fidelity` (`crates/fidelity`): rasterizes PDFs in process (hayro) and scores a PDF against a reference page by page — layout (ink density SSIM), pixel SSIM, ink difference, missing pages — with diff images; `compare` for any two PDFs, `report` for every fixture with Typst and LibreOffice against `reference-word.pdf` (or each other), `--check` against `visual_min_layout`.

### Server
- Gotenberg 9 in the bundled image; PDF/A works with Gotenberg 8 and 9 (the form field is chosen from `GET /version`).
- Stored, versioned templates in `BLOOMCAST_TEMPLATE_DIR`: `GET/POST /v1/templates`, `GET/PUT/DELETE /v1/templates/{id}`, `…/schema`, `…/file`; render, lint and schema by `template.id` (+ `version`). Uploads with errors are refused; re-uploading the same bytes adds no version.
- Compiled templates cached in memory by SHA-256 (inline ones too).
- `GET /openapi.json` (OpenAPI 3.1).
- Batch jobs (ADR 0006): `POST /v1/jobs` renders one template with many data items in the background; `GET /v1/jobs/{id}` (status per item), `…/items/{n}`, `…/result` (ZIP), `DELETE`. Webhook on completion, only to hosts in `BLOOMCAST_WEBHOOK_HOSTS`, signed with `BLOOMCAST_WEBHOOK_SECRET` (HMAC-SHA256). Jobs live in memory (`BLOOMCAST_JOB_TTL_SECS`, `BLOOMCAST_JOB_MAX`, `BLOOMCAST_JOB_MAX_ITEMS`).
- `docker/compose.yaml` starts the server alone, with PDFs from the Typst backend; `docker/compose.libreoffice.yaml` adds Gotenberg for XLSX/PPTX PDFs and documents outside the Typst subset (ADR 0007 step 1).
- `GET /v1/stats`: PDFs made per backend, and fallbacks of `engine=auto` counted per feature the skipped backend could not lay out. `ConvertError::Unsupported` carries those features, and `Converted::skipped` lists the backends passed over.

### Bindings
- Python (`bindings/python`, PyO3 + abi3 wheels): `Engine`, `compile`, `render`, `render_with_report`, `lint`, `schema`, `BloomcastError`; takes `bytes`, `Decimal` and `date` in data; renders without the GIL.
- WASM (`bindings/wasm`, wasm-bindgen) for browsers and Node, byte-identical to the native engine, with an in-browser demo page (lint, schema, sample data, render).
- Supported runtimes: Node 22+ and CPython 3.10+ (older versions are past their end of life; CI tests the oldest and the newest).

### Engine
- Tags split across runs by Word are merged (W103 when the runs differ in formatting); template formatting is kept.
- Compile once (serializable IR), render many; deterministic output.
- `Engine::render` returns `Rendered { document, diagnostics }`; `document` is in the template's format (DOCX, XLSX or PPTX).
- Rendering is about twice as fast on large documents: the post-render repairs read each part fewer times (ID check in one pass, the tree reused when no empty table goes, comment stripping skipped when there is none). `criterion` benchmarks in `crates/core/benches` and `crates/typst/benches`.
- Duplicate IDs from repetition made unique; empty cells/tables repaired; a marker paragraph carrying a section break is kept, so sections never merge.
- Comments stripped by default (W104 when kept); tracked changes left in a template are a warning (W105).
- Errors and warnings with locations (part, paragraph, table cell, snippet); strict mode turns data warnings into E011.
- JSON Schema of the data inferred from the tags (`CompiledTemplate::schema`), and data checked against it without rendering (`Engine::validate`: W101/W102 with JSON Pointers, also for tags a condition would skip).
- Safety limits on packages (zip bomb, zip slip, DTD); templates cannot run code or read files.

### Tools
- CLI: `bloomcast lint` (text/JSON, `--data` to check data), `bloomcast schema`, `bloomcast render` (stdin/stdout, `--strict`, `--locale`, `--image-dir`).
- Server: `POST /v1/render` (DOCX, PDF, PDF/A through Gotenberg), `POST /v1/lint` (with optional `data`; W201 for features a PDF backend cannot lay out), `POST /v1/schema`, `GET /healthz`; Docker compose with fonts.
- In-process Typst PDF backend (experimental, `BLOOMCAST_FONT_DIR`): paragraphs, styles, tables, lists, footnotes, headers/footers with page numbers, pictures, paragraph borders and shading, sections, endnotes, columns, tab stops with leaders, text wrapped around pictures at the column edge, frames and drop caps, EMF/WMF and legacy VML pictures, columns of unequal widths that fit on their page, lines between columns, columns balanced before a continuous break; vertical layout follows Word's rules closely enough that page breaks on real templates land on the same word as Word's. `engine=auto` tries it first and falls back to LibreOffice for documents outside its subset (`BLOOMCAST_AUTO_ORDER`, `X-Bloomcast-Fallback`).
- Node binding: `Engine`, `compile`, `render`, `renderWithReport`, `renderAsync`, `lint` (with optional data), `schema`, `BloomcastError`.

### Known limits
- The Typst backend does not yet draw frames placed from the page that text runs beside, unequal columns whose text flows on to the next column or page, or text wrapped around pictures in cells or centred between text; those documents go to LibreOffice.
- Not yet: host formatters and image resolvers from Node, Python and WASM.
