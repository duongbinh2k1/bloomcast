# 05 — Rendering engine (DOCX)

> Tiếng Việt: [vi/05-rendering-engine.md](vi/05-rendering-engine.md)

## DOCX structure to handle
A DOCX is a zip file containing XML parts:
- `word/document.xml` — document body
- `word/header*.xml`, `word/footer*.xml` — headers/footers (tags must be rendered here too)
- `word/footnotes.xml`, `word/endnotes.xml` (v1)
- `word/_rels/*.rels` — relationships (images, headers…)
- `word/media/*` — images
- `[Content_Types].xml` — content type declarations (must be updated when adding a new image format)
- `word/styles.xml`, `word/numbering.xml` — read, modify as little as possible

## Compile pipeline

1. **Unzip** → list of parts.
2. **Run normalization** (the hardest problem): Word often splits `{{customer_name}}` into several `<w:r>` because of spell-check, edit history (`w:rsidR`), bookmarks, `proofErr`. Algorithm:
   - Walk each paragraph `<w:p>`, concatenate the text of its `<w:t>` elements into a flat string with an offset map → (run, position).
   - Find tags in the flat string.
   - For each tag spanning several runs: move all of the tag's text into the **first run** (keeping the first run's `<w:rPr>`), remove the tag parts from later runs, keep text that does not belong to the tag. If the runs have different `rPr`, emit **W103** with the location: on real templates, no automatic rule picks the right formatting every time (`15-template-survey.md` §2.2).
   - Remove `<w:proofErr>` inside a tag. Keep `<w:bookmarkStart/End>` where they are (they end up next to the merged run): removing only one end of a bookmark pair would corrupt the document.
   - Runs left with no text and no other content after merging are removed; a `<w:t>` that gains leading/trailing whitespace gets `xml:space="preserve"`.
   - Do not touch runs with `<w:fldChar>`/`<w:instrText>` (fields) unless the tag lies entirely in displayed text.
3. **Tokenize + parse** tags into an AST per `04-template-syntax.md`.
4. **Determine the scope** of each block (inline/paragraph/row/table/section) from the common ancestor XML node of its opening and closing tags. Content controls (`w:sdt`/`w:sdtContent`) are transparent for the ancestor search: pass through them, never treat them as a boundary. Common ancestor `p` → inline; `tc`/`tr` → that row; `tbl` → the rows from the opening row to the closing row; anything else → the sibling paragraphs (or content controls, tables) from the opening one to the closing one. A unit holding only control tags is dropped and the block starts after it/ends before it (`04-template-syntax.md` §3).
5. **Build the IR**: a sequence of static XML *segments* interleaved with *dynamic nodes* (variables, loop blocks, condition blocks, images). Static segments are stored as bytes so rendering is just concatenation. Every `<w:t>` holding a tag gets `xml:space="preserve"` at compile time. The IR is serializable (`CompiledTemplate`, serde) for caching.
6. **Lint + generate the schema** from the IR.
7. **Cache** the IR by `sha256(template bytes) + engine version + configuration`.

## Render pipeline
1. Validate data against the schema (lenient/strict).
2. Walk the IR, writing to a `Vec<u8>`/streaming writer per part:
   - Variables: XML-escape (`& < > " '`), `\n` → `</w:t><w:br/><w:t xml:space="preserve">`, always set `xml:space="preserve"` when there is leading/trailing whitespace.
   - Loops: render the block content N times with a child context.
   - Conditions: pick the branch.
   - Paragraphs/rows left with only control tags → dropped.
3. **Rich text** (`{{~…}}`): compile decides the mode from where the tag stands (`ir/rich.rs`) and keeps the tag run's `w:rPr` content, plus the paragraph's `w:pPr` content when the tag is alone in a plain paragraph (no other visible content, bookmark, field or section break); the node then covers the whole `<w:p>`. Rendering reads the HTML into paragraphs/lists/tables (`richtext/html.rs`), then writes either runs between a closed and a reopened `<w:t>`/`<w:r>`, or new paragraphs and tables. Added run and paragraph properties are merged into the template's in schema order (`richtext/props.rs`). Links become `w:hyperlink` with an external relationship per URL (`rIdBloomcastLinkN`).
4. **Images**: add the file to `word/media/` (one part per distinct image, `bloomcast-imageN.ext`), a `Default` content type for its extension, and a relationship from each part that shows it (`rIdBloomcastImageN`, unused in that part); create a `<w:drawing>` with EMU sizes (1 cm = 360000 EMU) and namespaces declared on the drawing itself, `wp:docPr` ids from 100001 so headers and body do not collide. A tag in text closes the `<w:t>`, writes the drawing in the same run and reopens the `<w:t>`. A sample picture (tag in alt text) is compiled to an image node holding its `<w:drawing>` with the byte ranges of `r:embed` and every `cx`/`cy`; rendering swaps the relationship id and, only if a size is given, the extents.
5. **Unique IDs**: when duplicating content containing `w14:paraId`, `wp:docPr id`, bookmarks…, regenerate IDs so Word does not report a corrupt file. Done as a pass over each rendered part: the first occurrence keeps its value; later ones get a fresh `w14:paraId`/`w14:textId` (8 hex digits below `80000000`), `wp:docPr id` and bookmark `w:id` (max + 1, each `bookmarkEnd` follows the latest start with its old ID) and bookmark name (`name_2`, `name_3`…).
   Then **structure repairs**: a table left with no row is removed; a `w:tc` or `w:txbxContent` with no paragraph, or ending with a table, gets an empty `<w:p/>`.
6. Re-zip (keep `[Content_Types].xml` first, deflate compression).

## Known pitfalls
| Pitfall | Handling |
|---|---|
| Tag split across runs | Run normalization (step 2) |
| Smart quotes `“ ”` in expressions | Parser accepts both `"` and `“ ”` |
| Autocorrect changes `--`, `...` | Do not use these characters in the syntax |
| Duplicate IDs after duplication | Regenerate IDs |
| Empty table cell after removing content | Every `<w:tc>` must keep at least one `<w:p>` |
| Numbered lists when repeating paragraphs | Keep `w:numPr`; optional numbering restart (v1) |
| Tags in headers/footers | Render like document.xml, context = root |
| Track changes left in the template | W105 at compile (one per part, with counts); optional accept-all before compiling: not yet |
| Lone `{` in normal text | Only `{{` starts a tag; never merge beyond the current paragraph |
| Deleted text (`w:delText`) or field code (`w:instrText`) containing `{{` | Only search for tags in `<w:t>`; ignore `delText`/`instrText` |
| Other elements (`w:tab`, `w:br`, `w:drawing`, `fldChar`) inside a tag | Error with location, never silently removed |
| Non-deterministic output (random IDs, random zip order) | IDs increase from the current max; keep the original entry order; fixed zip entry timestamps |
| Non-PNG image declared as PNG | Detect the format from magic bytes |

## XLSX / PPTX (v1)
- XLSX (done, `crates/core/src/sheet/`, syntax in `04-template-syntax.md` §11): cell text is read from shared or inline strings; a cell with tags is written as an inline string (or a typed number/boolean when a tag is alone), and its emptied shared strings are blanked. Compile splits the sheet XML at `<sheetData>` and turns rows into `RowItem`s (rows, gaps, row blocks); shared formulas are expanded first. Render numbers rows as it goes and records, per template row, where each copy went (`RowMap`, copies identified by block and copy index); formulas are written as marks and finished once every row has its number, so a reference resolves to the same copy, to all copies (ranges) or to the first one. The XML after `</sheetData>` (merges, conditional formats, validations, links, page breaks) and the workbook's defined names and tables are moved through the same map; `calcChain.xml` is removed and `fullCalcOnLoad` set, since cached results are dropped.
- PPTX (done, `crates/core/src/slide.rs`, syntax in `04-template-syntax.md` §12): slides and their notes pages go through the Word pipeline, since DrawingML text (`a:p`/`a:r`/`a:t`) has the same shape: `normalize::drawingml(part)` switches off what is Word-only (`xml:space` on `a:t`, which the schema forbids; table and cell repairs, where an `a:tc` holds an `a:txBody`, not a paragraph; an empty text body gets an `<a:p/>`), run properties compare `a:rPr` attributes as well as children, and alt-text pictures are `p:pic` with `p:cNvPr`. A `scope="slide"` block is found after normalizing; its two tags are cut out (with their paragraph or shape when nothing else is left), the slide is normalized again and its IR wrapped in an `Each`/`If` node with `Scope::Slide`. Render produces one XML per copy; after the media are added, the first copy replaces the slide, others become new `slideN.xml` parts with the slide's relationships (not its notes), an `Override` content type, a presentation relationship and a `p:sldId` right after the original's; no copy deletes the slide, its notes and its `p:sldId`.

## Internal API (Rust, sketch)
```rust
pub struct Engine { formatters: FormatterRegistry, options: Options }

impl Engine {
    pub fn compile(&self, template: &[u8]) -> Result<CompiledTemplate, CompileError>;
}

pub struct CompiledTemplate { /* IR, lint report, schema */ }

impl CompiledTemplate {
    pub fn lint(&self) -> &LintReport;
    pub fn schema(&self) -> &serde_json::Value;
    pub fn render(&self, data: &serde_json::Value, ctx: &RenderContext) -> Result<Vec<u8>, RenderError>;
}

pub trait ImageResolver: Send + Sync { fn resolve(&self, reference: &str) -> Result<Vec<u8>, String>; } // closures work too
```
