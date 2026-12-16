// A light reading of a PPTX for the playground: each slide's text boxes,
// filled shapes, pictures and tables at their place on the slide, as plain
// data. Placeholders without a position take it from the layout or master;
// theme fonts, text styles and effects are not read.
import { markTags, type Run } from './docx'
import type { Package } from './zip'

export interface SlideParagraph { align?: 'left' | 'center' | 'right' | 'justify'; runs: Run[]; bullet: boolean }

export interface SlideItem {
  kind: 'text' | 'image' | 'table'
  /** Position and size as percentages of the slide. */
  x: number
  y: number
  w: number
  h: number
  fill?: string
  line?: string
  round?: boolean
  anchor?: 'top' | 'middle' | 'bottom'
  paragraphs?: SlideParagraph[]
  src?: string
  rows?: SlideParagraph[][][]
  widths?: number[]
}

export interface Slide { background?: string; items: SlideItem[] }

export interface Deck { width: number; height: number; slides: Slide[] }

const A = 'http://schemas.openxmlformats.org/drawingml/2006/main'
const P = 'http://schemas.openxmlformats.org/presentationml/2006/main'
const R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
const PT_EMU = 12700

const kids = (el: Element | null | undefined, ns: string, name: string): Element[] =>
  el ? Array.from(el.children).filter((c) => c.namespaceURI === ns && c.localName === name) : []
const kid = (el: Element | null | undefined, ns: string, name: string): Element | null => kids(el, ns, name)[0] ?? null
const deep = (el: Element | null | undefined, ns: string, name: string): Element | null =>
  el?.getElementsByTagNameNS(ns, name)[0] ?? null

function color(fill: Element | null): string | undefined {
  const srgb = kid(fill, A, 'srgbClr')?.getAttribute('val')
  return srgb && /^[0-9A-Fa-f]{6}$/.test(srgb) ? `#${srgb}` : undefined
}

interface Box { x: number; y: number; w: number; h: number }

function xfrm(el: Element | null): Box | null {
  const off = kid(el, A, 'off')
  const ext = kid(el, A, 'ext')
  if (!off || !ext) return null
  return { x: Number(off.getAttribute('x')), y: Number(off.getAttribute('y')), w: Number(ext.getAttribute('cx')), h: Number(ext.getAttribute('cy')) }
}

/** Font size of a run in slide widths (%), from points. */
function paragraphs(body: Element | null, slideWidth: number, tags: boolean, fallbackPt: number): SlideParagraph[] {
  return kids(body, A, 'p').map((p) => {
    const ppr = kid(p, A, 'pPr')
    const algn = ppr?.getAttribute('algn')
    const runs: Run[] = []
    for (const c of Array.from(p.children)) {
      if (c.namespaceURI !== A) continue
      if (c.localName === 'br') { runs.push({ text: '', gap: 'break' }); continue }
      if (c.localName !== 'r' && c.localName !== 'fld') continue
      const rpr = kid(c, A, 'rPr')
      const sz = rpr?.getAttribute('sz')
      const pt = sz ? Number(sz) / 100 : fallbackPt
      runs.push({
        text: kid(c, A, 't')?.textContent ?? '',
        bold: rpr?.getAttribute('b') === '1',
        italic: rpr?.getAttribute('i') === '1',
        underline: !!rpr?.getAttribute('u') && rpr.getAttribute('u') !== 'none',
        color: color(kid(rpr, A, 'solidFill')),
        // Relative to the slide width: the view scales it with cqw.
        size: (pt * PT_EMU * 100) / slideWidth,
      })
    }
    return {
      align: algn === 'ctr' ? 'center' : algn === 'r' ? 'right' : algn === 'just' ? 'justify' : undefined,
      runs: tags ? markTags(runs) : runs,
      bullet: !!kid(ppr, A, 'buChar') || !!kid(ppr, A, 'buAutoNum'),
    }
  })
}

interface Ctx { pkg: Package; rels: Map<string, string>; width: number; height: number; tags: boolean; placeholders: Map<string, Box> }

function pct(b: Box, ctx: Ctx): Pick<SlideItem, 'x' | 'y' | 'w' | 'h'> {
  return { x: (b.x / ctx.width) * 100, y: (b.y / ctx.height) * 100, w: (b.w / ctx.width) * 100, h: (b.h / ctx.height) * 100 }
}

function phKey(el: Element): string[] {
  const ph = deep(el, P, 'ph')
  if (!ph) return []
  const type = ph.getAttribute('type') ?? 'body'
  return [`idx:${ph.getAttribute('idx') ?? ''}`, `type:${type}`]
}

async function shapes(tree: Element, ctx: Ctx, out: SlideItem[]): Promise<void> {
  for (const el of Array.from(tree.children)) {
    if (el.namespaceURI !== P) continue
    if (el.localName === 'grpSp') { await shapes(el, ctx, out); continue }
    if (el.localName === 'sp') {
      const spPr = kid(el, P, 'spPr')
      let box = xfrm(kid(spPr, A, 'xfrm'))
      const ph = phKey(el)
      if (!box) for (const k of ph) { box = ctx.placeholders.get(k) ?? null; if (box) break }
      if (!box) continue
      const body = kid(el, P, 'txBody')
      const type = deep(el, P, 'ph')?.getAttribute('type') ?? ''
      const fallback = type === 'title' || type === 'ctrTitle' ? 40 : 18
      const anchor = kid(body, A, 'bodyPr')?.getAttribute('anchor')
      const ln = kid(spPr, A, 'ln')
      out.push({
        kind: 'text',
        ...pct(box, ctx),
        fill: color(kid(spPr, A, 'solidFill')),
        line: kid(ln, A, 'noFill') ? undefined : color(kid(ln, A, 'solidFill')),
        round: kid(spPr, A, 'prstGeom')?.getAttribute('prst') === 'roundRect',
        anchor: anchor === 'ctr' ? 'middle' : anchor === 'b' ? 'bottom' : 'top',
        paragraphs: body ? paragraphs(body, ctx.width, ctx.tags, fallback) : [],
      })
    } else if (el.localName === 'pic') {
      const box = xfrm(kid(kid(el, P, 'spPr'), A, 'xfrm'))
      const target = ctx.rels.get(deep(el, A, 'blip')?.getAttributeNS(R, 'embed') ?? '')
      const src = target ? await ctx.pkg.image(target) : undefined
      if (box && src) out.push({ kind: 'image', ...pct(box, ctx), src })
    } else if (el.localName === 'graphicFrame') {
      const box = xfrm(kid(el, P, 'xfrm'))
      const tbl = deep(el, A, 'tbl')
      if (!box || !tbl) continue
      const grid = kids(kid(tbl, A, 'tblGrid'), A, 'gridCol').map((g) => Number(g.getAttribute('w')) || 1)
      const total = grid.reduce((a, b) => a + b, 0) || 1
      out.push({
        kind: 'table',
        ...pct(box, ctx),
        widths: grid.map((g) => (g / total) * 100),
        rows: kids(tbl, A, 'tr').map((tr) =>
          kids(tr, A, 'tc').map((tc) => paragraphs(kid(tc, A, 'txBody'), ctx.width, ctx.tags, 18)),
        ),
      })
    }
  }
}

function background(doc: Document | null): string | undefined {
  return color(deep(deep(doc?.documentElement, P, 'bg'), A, 'solidFill'))
}

/** Positions of the placeholders of a layout or master, by idx and type. */
function placeholderBoxes(doc: Document | null, into: Map<string, Box>): void {
  const tree = deep(doc?.documentElement, P, 'spTree')
  for (const sp of kids(tree, P, 'sp')) {
    const box = xfrm(kid(kid(sp, P, 'spPr'), A, 'xfrm'))
    if (!box) continue
    for (const k of phKey(sp)) if (!into.has(k)) into.set(k, box)
  }
}

/** The presentation's slides, in order; `tags` marks `{{…}}` for templates. */
export async function preview(pkg: Package, tags: boolean): Promise<Deck> {
  const pres = await pkg.xml('ppt/presentation.xml')
  if (!pres) throw new Error('no ppt/presentation.xml')
  const size = deep(pres.documentElement, P, 'sldSz')
  const width = Number(size?.getAttribute('cx')) || 9_144_000
  const height = Number(size?.getAttribute('cy')) || 5_143_500
  const presRels = await pkg.rels('ppt/presentation.xml')
  const slides: Slide[] = []
  for (const id of kids(kid(pres.documentElement, P, 'sldIdLst'), P, 'sldId')) {
    const part = presRels.get(id.getAttributeNS(R, 'id') ?? '')
    if (!part) continue
    const doc = await pkg.xml(part)
    if (!doc || doc.documentElement.getAttribute('show') === '0') continue
    const rels = await pkg.rels(part)
    const layoutPart = [...rels.values()].find((t) => t.includes('slideLayouts/'))
    const layout = layoutPart ? await pkg.xml(layoutPart) : null
    const masterPart = layoutPart ? [...(await pkg.rels(layoutPart)).values()].find((t) => t.includes('slideMasters/')) : undefined
    const master = masterPart ? await pkg.xml(masterPart) : null
    const placeholders = new Map<string, Box>()
    placeholderBoxes(layout, placeholders)
    placeholderBoxes(master, placeholders)
    const items: SlideItem[] = []
    const tree = deep(doc.documentElement, P, 'spTree')
    if (tree) await shapes(tree, { pkg, rels, width, height, tags, placeholders }, items)
    slides.push({ background: background(doc) ?? background(layout) ?? background(master), items })
  }
  return { width, height, slides }
}
