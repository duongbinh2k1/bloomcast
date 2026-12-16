// A light reading of a DOCX for the playground's previews: the body's
// paragraphs, runs, tables and inline pictures, enough to show what a
// template says and what the rendered file holds. It is not a layout
// engine (no styles.xml, numbering or pagination), and it builds plain data
// that Vue renders as text, so nothing from the file reaches the page as HTML.

export interface Run {
  text: string
  bold?: boolean
  italic?: boolean
  underline?: boolean
  strike?: boolean
  caps?: boolean
  color?: string
  /** Font size relative to the 10.5 pt the sheet is set in. */
  size?: number
  /** Part of a `{{…}}` tag (template preview). */
  tag?: boolean
  image?: { src: string; width: number; height: number }
  /** A tab or a line break. */
  gap?: 'tab' | 'break'
}

export interface Paragraph {
  kind: 'p'
  align?: 'left' | 'center' | 'right' | 'justify'
  before: number
  after: number
  indent: number
  runs: Run[]
}

export interface Cell {
  blocks: Block[]
  colspan: number
  rowspan: number
  fill?: string
  borders: { top: boolean; bottom: boolean; left: boolean; right: boolean }
}

export interface Table {
  kind: 'table'
  widths: number[]
  rows: Cell[][]
}

export type Block = Paragraph | Table

export interface DocxPreview {
  blocks: Block[]
  /** Object URLs made for pictures; revoke them when the preview goes. */
  urls: string[]
}

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
const R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
const BASE_PT = 10.5
const TAG = /\{\{[\s\S]*?\}\}/g

// ---- zip -------------------------------------------------------------

interface Entry { method: number; size: number; offset: number }

function entries(zip: Uint8Array): Map<string, Entry> {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength)
  let end = -1
  for (let i = zip.length - 22; i >= Math.max(0, zip.length - 65_557); i--) {
    if (view.getUint32(i, true) === 0x06054b50) { end = i; break }
  }
  if (end < 0) throw new Error('not a zip file')
  const count = view.getUint16(end + 10, true)
  let at = view.getUint32(end + 16, true)
  const out = new Map<string, Entry>()
  const names = new TextDecoder()
  for (let n = 0; n < count && at + 46 <= zip.length; n++) {
    if (view.getUint32(at, true) !== 0x02014b50) break
    const method = view.getUint16(at + 10, true)
    const size = view.getUint32(at + 20, true)
    const nameLen = view.getUint16(at + 28, true)
    const extraLen = view.getUint16(at + 30, true)
    const commentLen = view.getUint16(at + 32, true)
    const local = view.getUint32(at + 42, true)
    const name = names.decode(zip.subarray(at + 46, at + 46 + nameLen))
    // A damaged entry is skipped rather than read past the end of the file.
    if (local + 30 <= zip.length) {
      const headerLen = 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true)
      if (local + headerLen + size <= zip.length) out.set(name, { method, size, offset: local + headerLen })
    }
    at += 46 + nameLen + extraLen + commentLen
  }
  return out
}

async function read(zip: Uint8Array, list: Map<string, Entry>, name: string): Promise<Uint8Array | null> {
  const e = list.get(name)
  if (!e) return null
  const raw = zip.subarray(e.offset, e.offset + e.size)
  if (e.method === 0) return raw
  if (e.method !== 8) return null
  const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream('deflate-raw'))
  return new Uint8Array(await new Response(stream).arrayBuffer())
}

// ---- document --------------------------------------------------------

const kids = (el: Element, name: string): Element[] =>
  Array.from(el.children).filter((c) => c.namespaceURI === W && c.localName === name)
const kid = (el: Element | null | undefined, name: string): Element | null =>
  el ? kids(el, name)[0] ?? null : null
const attr = (el: Element | null, name: string): string | null =>
  el?.getAttributeNS(W, name) ?? null
const on = (el: Element | null): boolean =>
  !!el && !['0', 'false', 'none'].includes(attr(el, 'val') ?? '1')
const twips = (v: string | null): number => (v ? Number(v) / 20 / BASE_PT : 0)

interface Ctx { rels: Map<string, string>; media: Map<string, string>; tags: boolean }

function runOf(r: Element, ctx: Ctx, out: Run[]): void {
  const pr = kid(r, 'rPr')
  const color = attr(kid(pr, 'color'), 'val')
  const sz = attr(kid(pr, 'sz'), 'val')
  const style: Omit<Run, 'text'> = {
    bold: on(kid(pr, 'b')),
    italic: on(kid(pr, 'i')),
    underline: on(kid(pr, 'u')),
    strike: on(kid(pr, 'strike')),
    caps: on(kid(pr, 'caps')),
    color: color && /^[0-9A-Fa-f]{6}$/.test(color) ? `#${color}` : undefined,
    size: sz ? Number(sz) / 2 / BASE_PT : undefined,
  }
  for (const c of Array.from(r.children)) {
    if (c.localName === 't') out.push({ ...style, text: c.textContent ?? '' })
    else if (c.localName === 'tab') out.push({ text: '', gap: 'tab' })
    else if (c.localName === 'br' || c.localName === 'cr') out.push({ text: '', gap: 'break' })
    else if (c.localName === 'drawing') {
      const blip = c.getElementsByTagNameNS('*', 'blip')[0]
      const extent = c.getElementsByTagNameNS('*', 'extent')[0]
      const target = ctx.rels.get(blip?.getAttributeNS(R, 'embed') ?? '')
      const src = target ? ctx.media.get(target) : undefined
      if (src && extent) {
        out.push({
          text: '',
          image: { src, width: Number(extent.getAttribute('cx')) / 9525, height: Number(extent.getAttribute('cy')) / 9525 },
        })
      }
    }
  }
}

/** Splits runs so `{{…}}` tags, even when Word split them, stand apart. */
function markTags(runs: Run[]): Run[] {
  const text = runs.map((r) => r.text).join('')
  const spans = Array.from(text.matchAll(TAG), (m) => [m.index!, m.index! + m[0].length])
  if (!spans.length) return runs
  const out: Run[] = []
  let at = 0
  for (const run of runs) {
    const start = at
    at += run.text.length
    if (!run.text) { out.push(run); continue }
    let cut = start
    const edges = spans.flatMap(([a, b]) => [a, b]).filter((x) => x > start && x < at)
    for (const edge of [...edges, at]) {
      const piece = run.text.slice(cut - start, edge - start)
      const tag = spans.some(([a, b]) => cut >= a && cut < b)
      out.push({ ...run, text: piece, tag })
      cut = edge
    }
  }
  return out
}

function paragraph(p: Element, ctx: Ctx): Paragraph {
  const pr = kid(p, 'pPr')
  const jc = attr(kid(pr, 'jc'), 'val')
  const spacing = kid(pr, 'spacing')
  const ind = kid(pr, 'ind')
  const runs: Run[] = []
  const walk = (el: Element): void => {
    for (const c of Array.from(el.children)) {
      if (c.namespaceURI !== W) continue
      if (c.localName === 'r') runOf(c, ctx, runs)
      else if (['hyperlink', 'ins', 'smartTag', 'sdt', 'sdtContent', 'fldSimple'].includes(c.localName)) walk(c)
    }
  }
  walk(p)
  return {
    kind: 'p',
    align: jc === 'center' ? 'center' : jc === 'right' || jc === 'end' ? 'right' : jc === 'both' ? 'justify' : undefined,
    before: twips(attr(spacing, 'before')),
    after: twips(attr(spacing, 'after')),
    indent: twips(attr(ind, 'left') ?? attr(ind, 'start')),
    runs: ctx.tags ? markTags(runs) : runs,
  }
}

function edge(el: Element | null): boolean | undefined {
  if (!el) return undefined
  return !['nil', 'none'].includes(attr(el, 'val') ?? 'nil')
}

function table(t: Element, ctx: Ctx): Table {
  const pr = kid(t, 'tblPr')
  const grid = kids(kid(t, 'tblGrid') ?? t, 'gridCol').map((g) => Number(attr(g, 'w')) || 1)
  const total = grid.reduce((a, b) => a + b, 0) || 1
  const styled = /grid/i.test(attr(kid(pr, 'tblStyle'), 'val') ?? '')
  const tb = kid(pr, 'tblBorders')
  const pick = (name: string): boolean => edge(kid(tb, name)) ?? styled
  const outer = { top: pick('top'), bottom: pick('bottom'), left: pick('left') || pick('start'), right: pick('right') || pick('end') }
  const innerH = pick('insideH')
  const innerV = pick('insideV')

  const trs = kids(t, 'tr')
  const rows: Cell[][] = []
  // Columns still covered by a vertical merge: column → cell that spans it.
  const open = new Map<number, Cell>()
  trs.forEach((tr, ri) => {
    const row: Cell[] = []
    let col = 0
    for (const tc of kids(tr, 'tc')) {
      const tcPr = kid(tc, 'tcPr')
      const span = Number(attr(kid(tcPr, 'gridSpan'), 'val')) || 1
      const vMerge = kid(tcPr, 'vMerge')
      const merge = vMerge ? attr(vMerge, 'val') ?? 'continue' : null
      if (merge === 'continue' && open.has(col)) {
        open.get(col)!.rowspan++
        col += span
        continue
      }
      const fill = attr(kid(tcPr, 'shd'), 'fill')
      const cb = kid(tcPr, 'tcBorders')
      const cell: Cell = {
        blocks: body(tc, ctx),
        colspan: span,
        rowspan: 1,
        fill: fill && /^[0-9A-Fa-f]{6}$/.test(fill) ? `#${fill}` : undefined,
        borders: {
          top: edge(kid(cb, 'top')) ?? (ri === 0 ? outer.top : innerH),
          bottom: edge(kid(cb, 'bottom')) ?? (ri === trs.length - 1 ? outer.bottom : innerH),
          left: edge(kid(cb, 'left')) ?? (col === 0 ? outer.left : innerV),
          right: edge(kid(cb, 'right')) ?? (col + span >= grid.length ? outer.right : innerV),
        },
      }
      if (merge === 'restart') open.set(col, cell)
      else for (let c = col; c < col + span; c++) open.delete(c)
      row.push(cell)
      col += span
    }
    rows.push(row)
  })
  return { kind: 'table', widths: grid.map((g) => (g / total) * 100), rows }
}

function body(el: Element, ctx: Ctx): Block[] {
  const out: Block[] = []
  for (const c of Array.from(el.children)) {
    if (c.namespaceURI !== W) continue
    if (c.localName === 'p') out.push(paragraph(c, ctx))
    else if (c.localName === 'tbl') out.push(table(c, ctx))
    else if (c.localName === 'sdt') out.push(...body(kid(c, 'sdtContent') ?? c, ctx))
  }
  return out
}

const IMAGE_TYPES: Record<string, string> = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', bmp: 'image/bmp' }

/** Reads `word/document.xml` of a DOCX; `tags` marks `{{…}}` for templates. */
export async function preview(bytes: Uint8Array, tags: boolean): Promise<DocxPreview> {
  const list = entries(bytes)
  const xml = await read(bytes, list, 'word/document.xml')
  if (!xml) throw new Error('no word/document.xml')
  const parse = (b: Uint8Array): Document =>
    new DOMParser().parseFromString(new TextDecoder().decode(b), 'application/xml')

  const rels = new Map<string, string>()
  const relXml = await read(bytes, list, 'word/_rels/document.xml.rels')
  if (relXml) {
    for (const rel of Array.from(parse(relXml).getElementsByTagName('Relationship'))) {
      if (rel.getAttribute('TargetMode') === 'External') continue
      const target = (rel.getAttribute('Target') ?? '').replace(/^\//, '').replace(/^(?!word\/)/, 'word/')
      rels.set(rel.getAttribute('Id') ?? '', target)
    }
  }
  const media = new Map<string, string>()
  const urls: string[] = []
  for (const target of new Set(rels.values())) {
    const type = IMAGE_TYPES[target.split('.').pop()?.toLowerCase() ?? '']
    if (!type) continue
    const data = await read(bytes, list, target)
    if (!data) continue
    const url = URL.createObjectURL(new Blob([data], { type }))
    media.set(target, url)
    urls.push(url)
  }

  const doc = parse(xml)
  const bodyEl = doc.getElementsByTagNameNS(W, 'body')[0]
  if (!bodyEl) throw new Error('no document body')
  return { blocks: body(bodyEl, { rels, media, tags }), urls }
}
