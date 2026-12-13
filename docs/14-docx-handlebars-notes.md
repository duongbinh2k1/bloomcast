# 14 — docx-handlebars code reading notes

> Tiếng Việt: [vi/14-docx-handlebars-notes.md](vi/14-docx-handlebars-notes.md)

> Read on 2026-12-12, version **0.3.3** (source from the crates.io package, MIT). Purpose: learn how tags split across runs by Word are merged and how rendering works, in preparation for S2–S7 in `12-development-plan.md`. Read only, not built or run.
> Source: <https://github.com/sail-sail/docx-handlebars>. The whole crate is only ~1,500 lines: `utils.rs` (run merging, row removal), `template.rs` (pipeline, image helper), `imagesize.rs`, `ole.rs`.

## 1. Pipeline
```
bytes → check the zip signature → unzip ALL entries into a HashMap<String, Vec<u8>>
      → for header*.xml, document.xml, footer*.xml:
          merge_handlebars_in_xml (run merging)
          → handlebars.render_template(raw XML, data)     ← renders directly over the XML string
          → fix_drawing_with_placeholders + remove rows carrying a marker
      → re-zip (iterating the HashMap)
```
- Uses the stock `handlebars` crate, `strict_mode = false` (missing variables → empty string). Helpers: `eq ne gt lt upper lower len img removeTableRow`.
- Value escaping: handlebars' default HTML escaping (`& < > " ' \` =` to entities) — valid in XML, but `\n` does **not** become `<w:br/>`.

## 2. Run merging algorithm (`utils.rs::merge_handlebars_in_xml`)
- Reads the whole XML with quick-xml, **counting `{`/`}` across every text node**. While the `{` count is > 0: skip (delete) **every** XML tag encountered and accumulate text; when balanced again, flush the text.
- On a simple example the result matches bloomcast's design: the tag's text moves into the first run (keeping the first run's `<w:rPr>`), and the closing tags of the last run are kept.

```
<w:r><w:rPr>B</w:rPr><w:t>{</w:t></w:r><w:r><w:t>{name}}</w:t></w:r>
→ <w:r><w:rPr>B</w:rPr><w:t>{{name}}</w:t></w:r>
```

### Bugs/limitations found (bloomcast must avoid them)
| # | Problem | Consequence | bloomcast does |
|---|---|---|---|
| 1 | Starts merging at a **single** `{` (no `{{` needed) and never stops if `}` is missing | Normal text with a lone `{` (e.g. JSON, formulas) → **swallows every XML tag after it** → corrupt file | Only triggers on `{{`; an unclosed tag in a paragraph → E001 error with location |
| 2 | Not limited to one paragraph `<w:p>` | A tag "spanning" several paragraphs/table cells gets joined into one, deleting paragraph boundaries | Normalize **per `<w:p>`**, never cross a paragraph |
| 3 | Counts the text of **every** node, including `w:delText` (deleted text in track changes), `w:instrText` (field code), text in drawings | Deleted text containing `{{` is merged into real text; fields get broken | Only read `<w:t>`; ignore `w:delText`; leave fields alone (`fldChar`/`instrText`) |
| 4 | Deletes **every** tag inside a tag | `<w:tab/>`, `<w:br/>`, `<w:drawing>`, `fldChar` inside a tag are **silently deleted** | Only `proofErr`, `bookmarkStart/End` and later runs' `rPr` may be dropped; any other element inside a tag → error with location |
| 5 | No handling of smart quotes `“ ”` (Word converts `"` automatically) | `{{#if (eq tier "VIP")}}` does not match | Parser accepts `“ ”` (already in `05` §pitfalls) |
| 6 | Works on a `String` of the whole file, with many copies | Memory-hungry on large files | Stream per paragraph |

## 3. Rendering over raw XML — the loop scope problem
- `{{#each}}…{{/each}}` duplicates **exactly the XML substring** between the two tags. With both tags in the same `<w:t>` it works (inline loop); with the tags in two different cells/paragraphs, the duplicated XML is an unbalanced slice (`</w:t></w:r></w:p></w:tc>…<w:tc><w:p><w:r><w:t>`).
- Their fix: the `{{removeTableRow}}` helper prints a fixed UUID; after rendering, every `<w:tr>` containing that UUID is deleted. Authors must put `{{#each}}` and `{{/each}}` in **helper rows** containing `{{removeTableRow}}` so the "junk" rows get deleted. Clever, but hard to teach to business users, and **there are no checks**, so unbalanced XML produces a corrupt file without any error.
- **Confirms bloomcast's differentiation**: scope is determined **structurally** (paragraph/row/table, `04-template-syntax.md` §3) through the IR (S4), never by rendering raw XML strings; a table row loop only needs `{{#each}}` in the first cell and `{{/each}}` in the last cell of **that same row**.

## 4. Images (`img` helper)
- Closes `</w:t></w:r>`, inserts `<w:r><w:drawing>…</w:drawing></w:r>`, reopens `<w:r><w:t>` → then fixes the `<w:t><w:drawing>` strings with `replace`. The reopened run **loses the original run's `<w:rPr>`**.
- Always writes images as `media/{rid}.png` and declares content type `png` — even when the data is JPEG/GIF. Size is read from the image header (`imagesize.rs`), 1 px = 9525 EMU.
- `rId`, `docPr id` (9 digits), `wp14:anchorId` are **random UUID-based** → non-deterministic output; `docPr id` may collide (low probability).
- The image helper is only registered for `document.xml` (headers/footers have their own `.rels` files, so it is not done there).
- bloomcast does: detect the image format by magic bytes, correct content type; deterministic incrementing IDs (current max id + 1); images in headers/footers use that part's own `.rels`; keep `rPr`.

## 5. Zip package & safety
- Unzips every entry into memory, with **no limits on size/compression ratio/entry count** → vulnerable to zip bombs.
- Checks the zip signature in the first 4 bytes; `ole.rs` detects OLE files (encrypted / .doc).
- Re-writes the zip by **iterating a HashMap** → random entry order, `[Content_Types].xml` not guaranteed first, non-deterministic output.
- Re-compresses every part (untouched parts are not kept byte-identical).
- bloomcast does: limits in `03-architecture.md` §Safety limits; entry order kept as in the original, `[Content_Types].xml` first; unchanged parts byte-identical.

## 6. Errors
- Errors are the handlebars crate's message strings (+ part file name), **with no paragraph/table/cell location** and no error codes; messages are in Chinese.
- No linter, no schema generation, no money/date/number→words formatters.

## 7. Worth taking
1. The core idea of run merging (move the tag's text into the first run, keep the first run's `rPr`) — **matches** the design in `05-rendering-engine.md`; keep it.
2. Reading image size from the header to compute the other dimension proportionally (`imagesize.rs`).
3. Detecting OLE2 to report "encrypted file / legacy .doc" clearly (office2pdf does this too).

## 8. Additions to the plan
- **S2 (run normalization)** — add tests for: a lone `{` in normal text; a tag containing `w:delText` (track changes); a tag spanning `<w:tab/>`/`<w:br/>`; a tag inside a field; an unclosed `{{` in a paragraph; a tag entirely inside one run (the XML must not be modified).
- **S5/S7** — **determinism** tests: render the same input twice → byte-identical output (IDs, zip order, zip entry timestamps).
- **S7 (images)** — detect PNG/JPEG/GIF by magic bytes; images in headers/footers.
- **Positioning (G3)** — the code shows docx-handlebars lacks exactly what bloomcast plans to do differently: structural scope, located errors, linter/schema, Vietnamese formatters, input safety, deterministic output. Their "render over raw XML" architecture is also hard to change into structural scope → contributing there would be nearly a rewrite. Gate G3 still needs a trial on real Vietnamese templates to confirm.
