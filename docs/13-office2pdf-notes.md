# 13 — office2pdf code reading notes

> Tiếng Việt: [vi/13-office2pdf-notes.md](vi/13-office2pdf-notes.md)

> Read on 2026-12-12, version **0.11.1** (source from the crates.io package). Purpose: learn how DOCX → Typst → PDF is done in order to write bloomcast's own `typst` backend ([ADR-0006](adr/0006-own-typst-backend-reference-office2pdf.md)). Read only, not built or run.
> Source: <https://github.com/developer0hye/office2pdf> (Apache-2.0). File paths below are relative to that crate's `src/`.

## 1. Size — the most important point
| Part | Lines of code (excluding tests) | Test lines |
|---|---|---|
| DOCX parser (`parser/docx*.rs`) | ~20,100 | ~28,500 |
| XLSX parser | ~14,000 | ~17,100 |
| PPTX parser | ~13,500 | ~16,400 |
| Render (Typst generation, fonts, PDF — shared) | ~42,600 | ~69,900 |
| IR | ~3,700 | ~1,000 |
| **Whole crate** | **~105,000** | ~155,000 |

- Built in ~10 months (0.1.0 on 2026-02-27); comments cite issues up to **#2300+** → each Word edge case is its own issue.
- Many constants are **hand-tuned against Word/LibreOffice output** (e.g. `JUSTIFIED_SPACING_FLOOR = "80%"`, a 6pt leading compensation for text boxes, LibreOffice's 0.15pt offset).
- **Consequence for bloomcast**: matching office2pdf is unrealistic. Our backend **must stick to the safe subset** and send everything else to Gotenberg. Estimated size of bloomcast's subset: roughly 8–15k lines (parser + codegen for paragraphs/runs/styles/tables/lists/inline images/headers-footers). The 6–10 week estimate is tight, with no slack.

## 2. Pipeline (`lib_pipeline.rs::convert_bytes`)
```
bytes ─► detect OLE2 (encrypted file) → UnsupportedEncryption error
      ─► extract fonts embedded in the file
      ─► Parser (DOCX/PPTX/XLSX) → (ir::Document, Vec<ConvertWarning>)   [wrapped in catch_unwind]
      ─► detect missing fonts → FallbackUsed warning
      ─► typst_gen → TypstOutput { source: String (Typst source), images: Vec<ImageAsset> }
      ─► pdf::compile → typst::compile::<PagedDocument> → typst_pdf::pdf → (PDF, page count)
      ─► ConvertResult { pdf, warnings, metrics (parse/codegen/compile ms, sizes, page count) }
```
Worth learning: **warnings are separate from errors** (render still produces a PDF, with a list of warnings), and **per-phase timings** are part of the result.

## 3. IR (`ir/`)
- `Document { metadata, pages: Vec<Page>, styles: StyleSheet }`.
- `Page` has 4 kinds: `Flow` (Word text), `FlowContinuous` (continuous section), `Fixed` (PPTX slide), `Sheet` (XLSX). bloomcast only needs **`Flow`**.
- `FlowPage { size, margins, content: Vec<Block>, header, footer, first_header, first_footer, columns, page_numbering, … }` — each Word section becomes one `FlowPage`.
- `Block` is an enum: `Paragraph`, `Table`, `List`, `Image`, `PageBreak`, `ColumnBreak`, plus many kinds outside bloomcast's subset (`FloatingTable`, `TextFrame`, `FloatingImage`, `FloatingTextBox`, `Chart`, `MathEquation`, `TableOfContents`…).
- `Paragraph { style: ParagraphStyle, runs: Vec<Run> }`, `Run { text, style: TextStyle, href, footnote, inline_box }`.
- **Styles are fully resolved at parse time**: the IR does not keep the style inheritance chain. Each paragraph/run carries the merged style (docDefaults → `basedOn` style → direct formatting). Codegen never needs to understand Word's cascade.
- `Table { rows, column_widths, header_row_count, … }`, `TableCell { content: Vec<Block>, col_span, row_span, border, background, … }`. The IR has `row_span` (the README says rowspan only warns in some cases — needs real testing).
- PAGE/NUMPAGES fields are encoded as **sentinel characters** in the text (`U+0011`, `U+0012`), replaced by `counter(page)` in codegen. A neat trick, easy to reuse.

## 4. DOCX parser (`parser/docx.rs` + ~40 `docx_context_*` files)
- Uses **`docx-rs` (their own fork)** for the main model, plus **dozens of raw XML scans with quick-xml** for what docx-rs lacks: columns, page borders, page numbering, line numbering, section vertical alignment, kerning, ligatures, theme fonts, default language, frames (`framePr`), wrap…
  → **Lesson for Q8**: a high-level model (docx-rs) is not enough; you end up reading raw XML anyway → supports bloomcast's decision to **write its own `ooxml` layer on quick-xml** shared by core/linter/converter.
- Order: expand altChunk → read settings (default tab, compat mode, auto-hyphenation) → pre-scan assets → `docx_rs::read_docx` → numbering → image/hyperlink maps → **style map** → numbering map → headers/footers → walk `document.children`, each element wrapped in `catch_unwind`.
- Style cascade (`docx_styles.rs`): `build_style_map` builds the `basedOn` chain, `merge_paragraph_style` / `merge_text_style` merge explicit styles into resolved ones; a missing `styles.xml` falls back to **Word's built-in defaults**.
- Lists (`docx_lists.rs`): `build_numbering_map` + `group_into_lists` group consecutive paragraphs with `numPr` into `Block::List`.
- Tables (`docx_tables.rs`): `convert_table`, nesting limit `MAX_TABLE_DEPTH = 64`.
- Defensive: depth limits, `catch_unwind` around each element, partial failures → `ParseSkipped` warning instead of failing the whole file.

## 5. Typst code generation (`render/typst_gen*.rs`)
- Generates **Typst source as a string** (`String`), with images supplied as virtual files. Roughly ~2 KB of source per page.
- Page: `#set page(width:…pt, height:…pt, margin: (…))`, headers/footers via `#set page(header: …, footer: …)`.
- Tables: `#table(...)` with `table.header(repeat: true, …)` for repeated header rows; non-repeated headers use `repeat: false`.
- **Escaping text in markup is a major bug source** (`typst_gen_text.rs::escape_typst`); each rule is tied to an issue:
  - Normalize to **NFC** before escaping (matches bloomcast's Vietnamese requirement).
  - Escape `# * _ \` < > @ \ ~ / $ [ ] { } " ' -` (quotes and `-` because Typst turns them into smart quotes / en dashes / minus signs).
  - At line start: `-`, `+`, `=` are read as list/heading; `"2026. "` is read as a numbered list → the dot must be escaped.
  - `\n` → `#linebreak();` (the `;` keeps the next character from being parsed as a function call).
  - Runs of spaces get collapsed by markup → emitted as a code string `#"   ";`.
- **Lesson for bloomcast**: instead of escaping markup, consider putting **all user text in code-mode strings** (`#"..."` or `#text(...)[#"..."]`) — only `\` and `"` need escaping, avoiding the whole class of bugs above. Need to measure whether it affects line breaking/kerning between runs (spike T1).

## 6. World and compilation (`render/pdf.rs`)
- `MinimalWorld` implements `typst::World`:
  - `main()` = a virtual `main.typ`; `source()`/`file()` only return the source and images from a `HashMap<String, Bytes>`, every other path → `NotFound` (**never reads the disk** — exactly bloomcast's safety requirement).
  - `font()` is cached by index; prefers the legacy `kern` table to match how Office sets text.
  - `today()` returns `None` → deterministic output.
- Compilation: `typst::compile::<PagedDocument>(&world)` → `typst_pdf::pdf(&doc, &PdfOptions { standards, timestamp, tagged, .. })`. PDF/A-2b via `typst_pdf::PdfStandard::A_2b`, PDF/UA via `Ua_1`.
- **comemo cache**: `TypstCompilationGuard` calls `comemo::evict(0)` when a compile batch starts so memory does not grow over time — **mandatory on a long-running server**.
- Versions: `typst`, `typst-pdf`, `typst-layout`, `typst-kit` all at **0.15** (since 0.15 `PagedDocument` is no longer re-exported from `typst`; `typst-layout` is needed).

## 7. Fonts (`render/font_subst.rs`, `font_context.rs`, `fonts/`)
- Native: scans **system fonts** (process-wide cache) + user-added paths. WASM: embedded fonts only.
- Substitution table by class (serif/sans): `Calibri → Carlito → Liberation Sans`, `Times New Roman ↔ Liberation Serif/Tinos`, `Arial ↔ Liberation Sans/Arimo`…; emits a `FallbackUsed { from, to }` warning.
- Bundled fonts (~4.8 MB): Noto Sans/Serif, Noto Sans CJK SC, Selawik (Segoe UI substitute), with OFL license files.
- **bloomcast differs**: the server does **not** scan system fonts; it only uses an explicit `FontSet` (deterministic, identical on every machine). The substitution table and fallback warnings are worth borrowing. Fonts need full Vietnamese diacritics (Noto has them).

## 8. Testing
- Very dense unit tests, mostly **asserting the generated Typst source** (e.g. `typst_gen_table_codegen_tests.rs`) and the IR structure after parsing (`tests/docx_fixtures.rs`).
- Has `pdf_validation`, `perf_validation`, `public_visual_audit`, `bulk_conversion`; fixtures are not in the crates.io package (get them from GitHub if needed).
- **Lesson**: test at 3 layers — IR after parsing, generated Typst source (snapshots), PDF/images — to know which layer a bug is in.

## 9. Mapping onto bloomcast's T1–T6 plan
| Step (12-development-plan.md, v0.2) | Read closely in office2pdf | bloomcast does differently |
|---|---|---|
| T1 World + page + paragraphs/runs | `render/pdf.rs` (MinimalWorld, comemo guard), `typst_gen.rs::write_page_setup`, `typst_gen_text.rs` | Fonts only from `FontSet`; user text as code-mode strings |
| T2 Style inheritance | `parser/docx_styles.rs` (`build_style_map`, `merge_*`), `word_built_in_doc_defaults` | Read `styles.xml` with the `ooxml` crate; resolve everything at parse time like they do |
| T3 Tables | `parser/docx_tables.rs`, `render/typst_gen_tables.rs` (repeated headers, spans, borders) | Try vertical merges on real templates right away |
| T4 Lists | `parser/docx_lists.rs`, `numbering.rs`, `render/typst_gen_lists.rs` | Bullets + basic multi-level numbering only |
| T5 Images, headers/footers, PAGE/NUMPAGES | `docx_media.rs`, `docx_sections.rs`, sentinels `U+0011/U+0012` | Inline images only, default + first-page headers/footers |
| T6 Detecting features outside the subset | How they emit `ParseSkipped`/warnings | Detection shared with the linter (W201) |

## 10. Decisions drawn
1. Keep a **style-resolved IR**, `Flow` pages only, only the `Block`s in the subset.
2. **Our own `ooxml` layer** is right (they use docx-rs but still scan raw XML heavily).
3. User text → **code-mode strings** in Typst (try in T1), keep NFC.
4. The World **never reads the disk**, `today() = None`, **evict comemo** periodically.
5. Warnings separate from errors; `catch_unwind` around each element; depth limits.
6. Pin `typst`/`typst-pdf`/`typst-layout` to the same version (0.15 at the time of reading).
7. Do not chase office2pdf's coverage; everything outside the subset → Gotenberg.

## 11. Lessons from building bloomcast-typst (2026-12)
1. Word **collapses** the gap at a paragraph boundary to the larger of `w:after` above and `w:before` below; it does not add them (office2pdf's Word probes, confirmed by LibreOffice on our samples).
2. Line box: the baseline sits `ascent + line gap` below the line top; a `w:lineRule="auto"` multiple above 1 adds its extra **below** the line, below 1 it scales the whole box; an exact line splits its extra above and below. Put the full pitch in the line box (`top-edge`/`bottom-edge`), not in `leading`, which Typst only adds between lines.
3. Since Typst 0.13 inline content alone in a block is **not a paragraph**: `first-line-indent`/`hanging-indent` set on `par` do nothing unless the content is wrapped in an explicit `par[...]`.
4. Weak `v` at the top of a container is dropped: a table cell's first `w:before` must be emitted as strong space.
5. PDF/A needs a document date: pass the creation time in, the World still has no clock.
6. Footnote paragraphs go in as runs: a block inside `footnote[...]` pushes the note number onto its own line.
7. Paragraph borders and shading belong to an inner block inside the indent padding: Typst's `outset` widens what the block paints (Word's 1.44pt overhang, side lines' `w:space`) without moving the text, and top/bottom insets reserve `space + width/2` because Typst centres a stroke on the block edge. Paragraphs sharing borders form one frame; paint the gap between them inside the earlier block rather than as spacing, or the shading breaks.
8. `w:widowControl`: documents generated by other tools often write `w:val="0"`, and Typst guards widows and orphans by default, so lift Typst's guard (`text.costs` widow/orphan 0%) for those paragraphs, or pages break a line early. When nothing in the style chain sets it, though, Word 2016 and LibreOffice both keep the guard on (measured: a paragraph without the element moved whole to the next page rather than leave its first line at the bottom); an earlier version of this note treated that case as off.
9. A word wider than its cell: Word starts it on a new line and breaks it at the line edge. Zero-width spaces between letters let Typst pull the word's head onto the previous line, and they stay in the PDF's text (search and copy break); compute the breaks from the font's advances instead and write mandatory breaks (U+2028), before the word and at each cut, which leave no character behind. Table-style `tblCellMar` and per-cell `tcMar` change the inner width enough to move these breaks.
10. Tab stops need measuring: Typst has none, and `h(1fr)` only fits a single right stop at the margin. Measuring the text before each tab inside a `context` and advancing to the first stop past the pen places centre and right stops, leaders (`box(width:, repeat(...))`) and default stops as Word does. Stops count from the margin, so the pen starts at the first-line indent; a paragraph stop with `w:val="clear"` removes a style stop at the same position, so stops are merged, not overlaid.
11. Typst has no text wrap, but a split can be found by measuring: lay the paragraphs out in the narrow column beside the picture, and binary-search the last word whose line still starts above the picture's bottom (`measure(...).height - line height < bottom`). The first part ends with `linebreak(justify: true)` so its last line stays justified, and the rest goes on at full width with no first-line indent or label. A paragraph with tabs is not split, as its tab layout measures it as a whole. Wraps that cannot be laid out must be refused in strict mode even though they are only found while writing the markup, or `engine=auto` would keep a picture drawn over its text.
12. Frames reuse the wrap layout: a frame text runs beside is a "picture" whose size Typst measures (`auto` reserve and bottom), and a drop cap is a frame whose capital is set with `top-edge: "cap-height"` and `bottom-edge: "baseline"`, so its foot lands on the baseline of the last line it spans. A frame anchored to the text is placed from the paragraph after it, and a frame stating only its wrapping places nothing (Word flows it). A `notBeside` frame stands between paragraphs, so the gap above goes before it; overlay frames and margin capitals take no room, so the gap goes on to the next paragraph.
13. A pen that only adds widths is wrong once a piece of text wraps. Where it ends on its last line can be measured: lay it out after `h(pen)` in a block as wide as the line and binary-search the widest `box` that still fits after it without adding a line; the pen is the line end less that width. Only wrapped pieces pay for the search.
14. A word wider than the line is not only a table-cell problem: a run of dots or underscores used as a fill-in line is one "word" too, and at the top level Typst lets it run off the page, losing what lies past the margin. Break overlong words against the column width everywhere, not just in cells. Comparing character counts against Word's PDF (not only page counts) is what found it.
15. Matching Word's page breaks is a sum of small vertical rules, each worth well under a line but adding up to one by the foot of a page: measure per-line vertical offsets against Word's PDF and look where the offset *steps*, not at the total. The steps found were an empty paragraph sized by an empty run's font, half-point borders, a trailing space wrapping a full line, the footnote separator's height and a footer taller than its margin.
16. EMF/WMF: office2pdf converts only EMF paths (no text, bitmaps or WMF) in its PPTX reader. For bloomcast a crate was enough, but only after testing candidates on real metafiles *and* on mutated ones: one candidate panicked on corrupted input, another refused a valid file. Test a parser of untrusted bytes with a quick mutation loop before adopting it, and pin it.
17. Some limits only show after layout (here: whether a grid standing in for unequal columns ran past its page). Rather than guess before typesetting, write a labelled `metadata` from a `context` block when the limit is crossed and query the label on the laid-out document; strict mode can still refuse and fall back.
18. Typst has no balanced columns, but `measure(width:, height:, block(columns(n, body)))` tells whether the text fits: it returns the tallest column, or exactly the given height when the text runs over. Halving on that height finds Word's balanced height in about a dozen measures, all inside one `context` block, with no extra compile.
19. A paragraph holding only a page break (`<w:p><w:r><w:br w:type="page"/></w:r></w:p>`), or ending with one, takes **no** line on the next page in Word 2016 (compatibility mode 15): measured line by line against a Word PDF, the next page starts at the same height as any other; LibreOffice agrees. An earlier note here said the opposite; the Typst backend kept a blank line and pushed a whole page about one line down. Settle such rules by measuring text positions in the Word PDF (`bloomcast-fidelity` points at the worst page), not by looking.
20. Typst applies `first-line-indent` to start-aligned text only. Word centres (or right-aligns) the first line in the width left after the indent, which real templates use to put a date or signature block in the right half of the page: emit the indent as a fixed `#h()` at the start of the paragraph instead.
21. A table wider than its column with `w:jc` right (or centre) runs past the left margin in Word, its right edge (or centre) where it belongs. Typst's `align` keeps an overflowing block at the start, so compute the left offset from the grid and the column width, negative if need be.
22. `w:trHeight` (default rule `atLeast`) counts the cell margins. Typst rows have no minimum height (a fixed track would clip), but a cell holding `grid(columns: (0pt, 1fr), box(height: h), body)` keeps the row at least `h` tall with the text aligned beside it.
23. Word breaks lines greedily, one line at a time. Typst's default for justified text weighs all breaks of the paragraph together (and may narrow spaces), so lines differ; `par(linebreaks: "simple")` matches Word better (measured line by line).
24. Unicode allows a break after `/`, Word does not: it keeps `and/or` or `1/2` whole. Box such words (`box[...]`) rather than inserting a word joiner, which would end up in copied and searched text.
25. Typst gives a line with no text in it no height, and drops a paragraph's last line when it holds only spacing. Two consequences: a measuring box must hold a character (`box(width: w)[\u{200B}]`), or a wrap it causes goes unseen; and a run of tabs that moves to new lines needs a zero-width character with each tab to keep its last line.
26. Measure positions by baseline, not glyph tops: `pdftotext -bbox` takes `yMin` from the font's declared ascent, which differs between Word's font and its metric-compatible stand-in.
