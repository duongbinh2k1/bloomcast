# PDF output

## Principles
- **Do not write a full docx→PDF layout engine** ([ADR 0004](../../adr/0004-pdf-converters.md)). That means rewriting Word (shaping, line breaking, tables, pagination, fields…): far too large, and not a differentiator.
- PDF goes through the `Converter` trait; backends are replaceable.
- **Fast path**: supports only a *safe subset* of Word features, translated to Typst. Outside the subset → LibreOffice fallback, for now: the plan to make Typst the only backend is [ADR 0007](../../adr/0007-drop-libreoffice.md) (proposed). The default `docker/compose.yaml` runs without LibreOffice; `docker/compose.libreoffice.yaml` adds it for XLSX/PPTX and documents outside the subset.
- Spreadsheets and presentations (`InputFormat::Xlsx`, `InputFormat::Pptx`) go to LibreOffice only: the Typst backend answers `Unsupported`, so `engine=auto` moves on.

## Trait
```rust
// crates/convert: object-safe without async_trait.
pub trait Converter: Send + Sync {
    fn name(&self) -> &'static str;   // "typst", "libreoffice"; used by engine= and X-Bloomcast-Engine
    fn convert(&self, input: Vec<u8>, request: ConvertRequest) -> ConvertFuture<'_>; // Result<Vec<u8>, ConvertError>
    fn gaps(&self, docx: &[u8]) -> Vec<Gap> { Vec::new() } // features it cannot lay out (W201)
}

pub struct ConvertRequest {
    pub input: InputFormat,           // Docx, Xlsx, Pptx
    pub output: OutputFormat,         // Pdf, PdfA2b
}
// ConvertError: Unavailable, Timeout, Backend, Unsupported (auto moves on to the next backend).
```

The `Router` tries the backends in the configured auto order and moves to the next when one reports `Unsupported` or fails; users can force a backend with the `engine=` parameter (no fallback then).

## Backends

### 1. Typst fast path (experimental in v0.2, stable in v0.3)
```
Rendered DOCX → bloomcast ooxml crate → DocModel (safe subset) → Typst source → typst crate → PDF
```

**Status (2026-12, crate `bloomcast-typst`, experimental):** started ahead of the roadmap because LibreOffice is the throughput bottleneck.
- Done: `World` (no disk, no clock), `FontSet` (folder scan, Word → metric-compatible substitutes), page size/margins, paragraphs and runs (font, size, bold/italic/underline/strike, color, highlight, super/subscript, caps), style cascade (docDefaults → `basedOn` chain → character styles → direct; theme fonts), alignment, indents, spacing before/after (the larger of the two at a paragraph boundary, as Word), line spacing from the face's metrics (ascent + descent + line gap; every line, a single one included, gets the full pitch, as in Word), page breaks, tables (grid widths, indent `tblInd`, per-side borders from the table style, `tblBorders` and each cell's `tcBorders`, cell shading, horizontal/vertical merges, repeated header rows, vertical alignment), PDF/A-2b, per-phase timings.
- Tab stops: left, centre and right stops with dot, hyphen, underscore or middle-dot leaders, stops inherited from styles (a paragraph stop replaces or clears the one at its position), the hanging indent as a stop, and default stops every `w:defaultTabStop` (settings) past the last one. Typst has no tab stops, so a paragraph with tabs is laid out in a `context`: the text between tabs is measured and each tab advances to its stop. Decimal stops are drawn as right stops (`decimal-tabs`). The pen follows wrapped text: when a piece between tabs wraps, its end on the last line is found by measuring, and a tab whose stop lies past the line's end starts a new line, as in Word.
- Approximated: border colour and width (always a 0.5pt black line).
- Also done: list numbering and bullets (`numbering.xml`: decimal/letter/roman/bullet formats, multi-level labels such as `1.a)`, counters shared by lists of one definition unless `startOverride` restarts them, `lvlRestart`, legal numbering, Symbol/Wingdings bullets mapped to Unicode, label then tab to the hanging indent), footnotes (Typst footnotes with Word's 2" separator), words wider than their table cell moved to a line of their own and broken there (after a slash or hyphen first, else between letters) as Word does, cell margins (`tcMar` over `tblCellMar`, direct or from the table style, over Word's 0.08" default), `keepLines`, and `widowControl` (on unless a style or the paragraph turns it off, as Word 2016 and LibreOffice lay it out; Typst's own widow/orphan guard is lifted for paragraphs that turn it off), row minimum heights (`w:trHeight`, held open by an empty column in the cell), and tables wider than their column aligned right or centred past the left margin as Word does.
- Headers and footers (default/first/even, `titlePg`, `evenAndOddHeaders`, header/footer distances), `PAGE`/`NUMPAGES` fields (complex and simple; other fields keep their cached result, as Word shows them until updated), pictures in the line and anchored to the paragraph, margin or page (PNG/JPEG/GIF/SVG/WebP, held in memory by the World), straight line shapes drawn as lines (a shape's blank fallback picture is skipped), other shapes drawn from their `mc:Fallback` picture.
- Paragraph borders and shading (`w:pBdr`, `w:shd`): painted from the left to the right indent with Word's 1.44pt overhang, side lines `w:space` outside the text, top/bottom lines taking their space and half their width from the paragraph; consecutive paragraphs with the same borders and indents share one frame (`between` line, shading through the gaps); single, dotted and dashed lines.
- Sections: each has its own page size, orientation, margins, header/footer (stories it does not name are inherited from the section before, as Word does; "first page" is the section's first page) and `pgNumType start`; next-page, even-page and odd-page breaks (a blank page in the previous section's layout when needed).
- Endnotes: numbered in `w:endnotePr` format (lower-case roman by default, `numStart`), the note's `w:endnoteRef` repeating the number, printed after the last section below a 2" rule (notes placed at each section's end are printed at the document's end too).
- Columns of equal width (`w:cols`, gap) and column breaks: a section starting a page sets the page's columns; a continuous section with columns of its own on a one-column page gets a `columns` block, so it stays on the same page.
- Lines between columns (`w:sep`) are drawn on the page background, mid-gap, from the top of the columns to the foot of the longest one on each page (markers at both ends of the columns, located after layout); this works for page columns, a continuous section's columns and unequal columns.
- Columns before a continuous break are balanced as in Word: a continuous section's own columns block takes the shortest height that holds all its text, found by halving between an even share of the text and the room left on the page (`measure` with an available height reports the tallest column, or that whole height when the text does not fit).
- Approximated: columns are not balanced when they are page columns, unequal, hold a column break, or are taller than the room left on the page (Word balances their last page; `column-balance`, the last case found after layout); a page break inside a continuous section's columns becomes a column break (`page-break-in-columns`); a continuous section break that changes the page setup or the header/footer starts a new page, since Typst only changes the page on a new one (`continuous-sections`); one that changes nothing is dropped; a double border line is drawn as one line in the middle of its band (`double-borders`); an anchored picture never pushes text aside (text wrap other than none is reported as `text-wrap`); a header taller than its margin overlaps the body instead of pushing it down.
- Text wrapped around a floating picture anchored to a paragraph: with square, tight or through wrapping and the picture at the left or right of the column, the anchor paragraph and the plain paragraphs after it run in a narrower column beside it (a two-column grid) while their lines start above the picture's bottom (`distB` included); the paragraph that crosses it is split between two words, found by measuring, the first part keeping justification. Top-and-bottom wrapping puts the picture in a block of its own above the paragraph. Tight and through wrapping follow the picture's rectangle, not its outline; lines above a picture placed lower in its paragraph also run beside it (`text-wrap-offset`).
- Frames (`w:framePr`, a style's and the paragraph's merged attribute by attribute): consecutive paragraphs with the same frame form one; a frame that states only its wrapping flows as a plain paragraph, as in Word. Text runs beside a frame anchored to the text at the left or right of the column with a width (the same layout as a wrapped picture, `w:hSpace` beside it, `w:vSpace` below); `notBeside` puts it in the flow at its horizontal place; `none` places it over the text from the page, margin or text. Drop caps: `drop` spans the next paragraph's first `w:lines` lines (cap height to the last spanned line's baseline), `margin` stands in the left margin. A `notBeside` frame placed from the page or margin is drawn in the flow (`frame-position`).
- Not yet (→ `Error::Unsupported` in strict mode, so the router can fall back): text wrapped around a picture in a table cell, header or footer, centred between two columns of text or placed from the page or margin vertically (`text-wrap`, found while writing the markup); frames text should run beside that are placed from the page or margin vertically, centred, without a width or outside the body (`frames`); columns of unequal widths whose text runs past the page or out of the last column (`unequal-columns`, found after layout), shapes without a fallback, floating VML shapes, and EMF/WMF pictures the converter cannot read (`images`).
- Columns of unequal widths: Typst only has equal columns, so each column's content up to a column break goes into a grid cell of that column's width and gap. Word gives the same page while every column fits on it; a marker placed after the grid tells, once laid out, whether it ran past its page, and strict mode then refuses the document (`unequal-columns`) so it goes to LibreOffice.
- EMF/WMF pictures (DrawingML, and VML: `w:pict`, and the preview picture of an embedded object in `w:object`, such as an equation) are converted to SVG with the [`metafile`](https://crates.io/crates/metafile) crate (Apache-2.0, pinned to an exact version as it is young and reads untrusted bytes; input and output capped at 16 MiB; fuzz target `crates/typst/fuzz`). Chosen over `emf-core`/`wmf-core`, which panicked on about 5% of corrupted EMF files and dropped embedded bitmaps; office2pdf only draws a subset of EMF paths. Known gap in `metafile` 1.0.1: when a WMF deletes an object that is still selected the slot is not freed, so a WMF that reuses slots this way (LibreOffice writes such files) fails to convert and the document falls back to LibreOffice.
- Server: `BLOOMCAST_FONT_DIR` registers it as `engine=typst`. `engine=auto` (the default) tries the backends in `BLOOMCAST_AUTO_ORDER` (default `typst,libreoffice`): Typst converts in strict mode, and a document outside the subset (`ConvertError::Unsupported`) or a Typst failure passes to LibreOffice. The reply names the backend in `X-Bloomcast-Engine` and, after a fallback, the reason in `X-Bloomcast-Fallback`; `GET /v1/stats` counts fallbacks per feature since the server started. A backend named explicitly gets no fallback: a document outside Typst's subset with `engine=typst` is `422 UNSUPPORTED_BY_ENGINE`. At most one conversion per CPU; Typst's memo cache is evicted after every compile (age 8).
- Measured in the same 4-CPU podman VM, different data on every request: small one-page document **~936 PDF/s, p50 16 ms** (LibreOffice: ~12 PDF/s, p50 0.6 s); 1,000-row table **~4.8 PDF/s** (LibreOffice ~1.7) — large tables are bound by Typst's table layout (~350 ms cold, ~200 MB while laid out). Four private sample templates convert in 9–28 ms each (cold, best-effort mode).
- Against Word (Dec 2026, three real templates filled with sample data and saved as PDF by Word 2016): the same page count on all three, the same words and characters (Word writes some capitals with combining accents, the engine NFC), lines within 0.6pt horizontally and, down the page, mostly within 1pt (at most ~3pt); every page break that can be matched falls on the same word. Getting there took Word's rules for: the height of a line without text (its tallest run, an empty run not counting), table borders taking height of their own (a row's top border, and the table's bottom one), spaces at the end of a paragraph hanging past the margin, `w:cantSplit` rows, the footnote separator as a paragraph line in the default style, footnote lines with Word's line pitch, and a header or footer taller than its margin pushing the text away. LibreOffice is not exact either: on the same files it breaks one page of another template seven words early.
- **Written in-house**, reading the code of [office2pdf](https://github.com/developer0hye/office2pdf) (Apache-2.0, already does DOCX → Typst) as a reference — see [ADR 0004](../../adr/0004-pdf-converters.md). Lessons are in `../notes/office2pdf.md` (written during M0).
- Shares the `ooxml` crate with core (no `docx-rs`) → the linter and the converter detect features identically, so W201 is accurate.
- Our own implementation of Typst's `World` trait: fonts from `FontSet`, no file/network reads; pin `typst` + `typst-pdf` to the same version.
- Generates **Typst source text** (easy to debug: the `.typ` file can be dumped when comparing fidelity). User text goes in as **code-mode strings** (`#"..."`) instead of markup, avoiding a whole class of escaping bugs office2pdf hit (see `../notes/office2pdf.md` §5).
- The World never reads the disk, `today()` returns `None`, the comemo cache is evicted periodically on the server.
- Fonts are loaded from `FontSet` (no system fonts on the server). office2pdf ships Typst's embedded fallback fonts.
- Subset build order: page/margins → paragraphs + runs (font, bold/italic, color, alignment) → style inheritance → tables (widths, borders, shading, merged cells, repeated header) → lists → inline images → headers/footers + PAGE/NUMPAGES.
- **Safe subset** (the first target; the status above lists what is done beyond it):

| Group | Supported |
|---|---|
| Page | Paper size, margins, orientation (one section) |
| Text | Font, size, bold/italic/underline, color, highlight |
| Paragraph | Alignment (incl. justify), indentation, spacing before/after, line spacing, keep-with-next |
| Styles | Paragraph/character style inheritance from `styles.xml`, docDefaults |
| Lists | Bullets, single-level and basic multi-level numbering |
| Tables | Fixed/auto column widths, borders, cell shading, horizontal/vertical merges, repeated header rows |
| Images | Inline |
| Headers/footers | Default + different first page; PAGE, NUMPAGES fields |
| Page breaks | Manual |

- **Outside the subset** (→ LibreOffice): text boxes, text wrap the backend cannot lay out (pictures in cells, centred or page-placed), unequal columns whose text flows from one column to the next, SmartArt, charts, WordArt, complex fields (TOC…).
- The server's `/v1/lint` emits a W201 warning for each feature outside the subset (`Converter::gaps`, `bloomcast_typst::subset_gaps`: found reading the document and writing the markup, without layout; `describe` names each feature for authors). The CLI and the Node binding do not carry the Typst backend, so they do not report it.
- Extend the subset based on real templates first: **anchored horizontal lines** under the national motto/heading (nearly every Vietnamese administrative document has one) and **footnotes** (`../notes/template-survey.md` §3).

### 2. LibreOffice via Gotenberg (v0.1, the initial default)
- Calls Gotenberg's (MIT) `POST /forms/libreoffice/convert` over HTTP. Image `gotenberg/gotenberg:9` (about 1.6 GB unpacked; `docker/gotenberg.Dockerfile` adds the metric-compatible fonts). Gotenberg 8 and 9 both work: PDF/A is asked for with `pdfa` on 8 and `nativePdfa` on 9, chosen from `GET /version`.
- Bundle fonts (Times New Roman, Arial, Calibri-compatible, common Vietnamese fonts) into a custom Gotenberg image.
- PDF/A through Gotenberg's options.

### 3. Microsoft Graph (v1, plugin)
- Upload the DOCX to the user's OneDrive/SharePoint, then `GET /drive/items/{id}/content?format=pdf` → 302 to a PDF download link. Closest to Word; needs a Microsoft 365 account and `Files.ReadWrite.All` (or equivalent).
- Known limitations (from Microsoft Q&A; no official quota documentation): encrypted files or files with sensitivity labels cannot be converted; reported timeouts around 47 s on large files; page counts sometimes differ from desktop Word; subject to general Graph throttling.

### 4. Commercial (plugins, users buy their own license)
- Aspose.Words, etc. — adapters only, not bundled.

## Fonts
- `FontSet` is the list of bundled fonts + user-provided fonts.
- A font substitution table (e.g. Calibri → Carlito, Cambria → Caladea) shared by all backends.
- The linter warns about template fonts missing from `FontSet`.
- Fonts embedded in the template (`word/fonts/`; Google Docs exports plain `.ttf`, Word uses byte-obfuscated `.odttf`) can be added to the `FontSet` for that render.
- **Vietnamese**: test stacked diacritics (ặ, ỗ, ữ…), precomposed (NFC) vs combining (NFD) — normalize to NFC when rendering.
