// A light reading of an XLSX for the playground: each sheet's cells with
// their text, bold, fill, alignment and borders, merged cells, column
// widths. Rendering drops the formulas' cached results (Excel recomputes
// them on open), so simple formulas (+ - * /, SUM, ROUND, COUNT, COUNTA,
// AVERAGE, MIN, MAX) are computed here; others show their formula text.
import { markTags, type Run } from './docx'
import type { Package } from './zip'

export interface SheetCell {
  runs: Run[]
  /** Formula text when it could not be computed here. */
  formula?: string
  bold: boolean
  italic: boolean
  size?: number
  color?: string
  fill?: string
  align?: 'left' | 'center' | 'right'
  border: boolean
  colspan: number
  rowspan: number
  numeric: boolean
}

export interface SheetRow { index: number; height?: number; cells: (SheetCell | null)[] }

export interface Sheet { name: string; widths: number[]; rows: SheetRow[] }

interface Style { bold: boolean; italic: boolean; size?: number; color?: string; fill?: string; align?: SheetCell['align']; border: boolean; format?: string }

const M = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
const R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
// Built-in number formats the samples use (ECMA-376 §18.8.30).
const BUILTIN_FORMATS: Record<string, string> = { '3': '#,##0', '4': '#,##0.00', '9': '0%', '10': '0.00%' }
const MAX_ROWS = 200
const MAX_COLS = 26

const all = (el: Element | Document, name: string): Element[] => Array.from(el.getElementsByTagNameNS(M, name))
const kid = (el: Element | null | undefined, name: string): Element | null =>
  el ? Array.from(el.children).find((c) => c.localName === name) ?? null : null
const argb = (c: Element | null): string | undefined => {
  const v = c?.getAttribute('rgb')
  return v && /^[0-9A-Fa-f]{8}$/.test(v) ? `#${v.slice(2)}` : undefined
}

function colIndex(ref: string): number {
  let n = 0
  for (const ch of ref.replace(/[^A-Z]/gi, '').toUpperCase()) n = n * 26 + ch.charCodeAt(0) - 64
  return n - 1
}
const rowIndex = (ref: string): number => Number(ref.replace(/[^0-9]/g, '')) - 1

async function styles(pkg: Package): Promise<Style[]> {
  const doc = await pkg.xml('xl/styles.xml')
  if (!doc) return []
  const formats = new Map<string, string>()
  for (const f of all(doc, 'numFmt')) formats.set(f.getAttribute('numFmtId') ?? '', f.getAttribute('formatCode') ?? '')
  const fonts = all(kid(doc.documentElement, 'fonts') ?? doc.documentElement, 'font')
  const fills = all(kid(doc.documentElement, 'fills') ?? doc.documentElement, 'fill')
  const borders = all(kid(doc.documentElement, 'borders') ?? doc.documentElement, 'border')
  const xfs = all(kid(doc.documentElement, 'cellXfs') ?? doc.documentElement, 'xf')
  return xfs.map((xf) => {
    const font = fonts[Number(xf.getAttribute('fontId') ?? 0)]
    const fill = fills[Number(xf.getAttribute('fillId') ?? 0)]
    const border = borders[Number(xf.getAttribute('borderId') ?? 0)]
    const pattern = kid(fill, 'patternFill')
    const h = kid(xf, 'alignment')?.getAttribute('horizontal')
    const sz = kid(font, 'sz')?.getAttribute('val')
    const fmtId = xf.getAttribute('numFmtId') ?? '0'
    return {
      bold: !!kid(font, 'b'),
      italic: !!kid(font, 'i'),
      size: sz ? Number(sz) / 11 : undefined,
      color: argb(kid(font, 'color')),
      fill: pattern?.getAttribute('patternType') === 'solid' ? argb(kid(pattern, 'fgColor')) : undefined,
      align: h === 'center' || h === 'centerContinuous' ? 'center' : h === 'right' ? 'right' : h === 'left' ? 'left' : undefined,
      border: !!border && Array.from(border.children).some((c) => c.getAttribute('style')),
      format: formats.get(fmtId) ?? BUILTIN_FORMATS[fmtId],
    }
  })
}

async function sharedStrings(pkg: Package): Promise<string[]> {
  const doc = await pkg.xml('xl/sharedStrings.xml')
  if (!doc) return []
  return all(doc, 'si').map((si) => all(si, 't').map((t) => t.textContent ?? '').join(''))
}

// ---- formulas ----------------------------------------------------------

type Value = number | string | null
type Lookup = (col: number, row: number) => Value

function evaluate(formula: string, get: Lookup): Value | undefined {
  const tokens = formula.match(/\s*([A-Z]+\$?\d*\$?:\$?[A-Z]+\$?\d+|\$?[A-Z]{1,3}\$?\d+|[A-Z]+(?=\()|\d+(?:\.\d+)?%?|"[^"]*"|[-+*/(),&<>=^])/gy)
  if (!tokens || tokens.join('').replace(/\s/g, '') !== formula.replace(/\s/g, '')) return undefined
  const ts = tokens.map((t) => t.trim())
  let i = 0
  const num = (v: Value | Value[]): number => {
    const x = Array.isArray(v) ? v[0] : v
    return typeof x === 'number' ? x : Number(x) || 0
  }
  const range = (t: string): Value[] => {
    const [a, b] = t.replace(/\$/g, '').split(':')
    const out: Value[] = []
    for (let r = rowIndex(a); r <= rowIndex(b); r++) for (let c = colIndex(a); c <= colIndex(b); c++) out.push(get(c, r))
    return out
  }
  const fns: Record<string, (args: Value[][]) => Value> = {
    SUM: (a) => a.flat().reduce<number>((s, v) => s + (typeof v === 'number' ? v : 0), 0),
    COUNT: (a) => a.flat().filter((v) => typeof v === 'number').length,
    COUNTA: (a) => a.flat().filter((v) => v !== null && v !== '').length,
    MIN: (a) => Math.min(...a.flat().filter((v): v is number => typeof v === 'number')),
    MAX: (a) => Math.max(...a.flat().filter((v): v is number => typeof v === 'number')),
    AVERAGE: (a) => { const n = a.flat().filter((v): v is number => typeof v === 'number'); return n.length ? n.reduce((s, v) => s + v, 0) / n.length : null },
    ROUND: (a) => { const f = 10 ** num(a[1] ?? [0]); return Math.round(num(a[0]) * f) / f },
  }
  const primary = (): Value | Value[] => {
    const t = ts[i++]
    if (t === undefined) throw new Error('end')
    if (t === '(') { const v = expr(); if (ts[i++] !== ')') throw new Error(')'); return v }
    if (t === '-') return -num(primary())
    if (t === '+') return num(primary())
    if (/^\d/.test(t)) return t.endsWith('%') ? parseFloat(t) / 100 : parseFloat(t)
    if (t.startsWith('"')) return t.slice(1, -1)
    if (t.includes(':')) return range(t)
    if (/^\$?[A-Z]{1,3}\$?\d+$/.test(t)) { const r = t.replace(/\$/g, ''); return get(colIndex(r), rowIndex(r)) }
    const fn = fns[t]
    if (!fn || ts[i++] !== '(') throw new Error(t)
    const args: Value[][] = []
    if (ts[i] !== ')') {
      for (;;) {
        const v = expr()
        args.push(Array.isArray(v) ? v : [v])
        if (ts[i] === ',') { i++; continue }
        break
      }
    }
    if (ts[i++] !== ')') throw new Error(')')
    return fn(args)
  }
  const term = (): Value | Value[] => {
    let v = primary()
    while (ts[i] === '*' || ts[i] === '/') { const op = ts[i++]; const w = num(primary()); v = op === '*' ? num(v) * w : num(v) / w }
    return v
  }
  const expr = (): Value | Value[] => {
    let v = term()
    while (ts[i] === '+' || ts[i] === '-' || ts[i] === '&') {
      const op = ts[i++]
      const w = term()
      v = op === '&' ? `${Array.isArray(v) ? v[0] : v ?? ''}${Array.isArray(w) ? w[0] : w ?? ''}` : op === '+' ? num(v) + num(w) : num(v) - num(w)
    }
    return v
  }
  try {
    const v = expr()
    if (i !== ts.length) return undefined
    const out = Array.isArray(v) ? v[0] ?? null : v
    return typeof out === 'number' && !Number.isFinite(out) ? undefined : out
  } catch {
    return undefined
  }
}

function formatNumber(n: number, format: string | undefined, lang: string): string {
  if (!format) {
    const places = Number.isInteger(n) ? 0 : Math.min(4, String(n).split('.')[1]?.length ?? 0)
    return new Intl.NumberFormat(lang, { useGrouping: false, maximumFractionDigits: places }).format(n)
  }
  // The first section of the code; quoted literals stay where they stand.
  const code = format.split(';')[0]
  const places = code.match(/0\.(0+)/)?.[1].length ?? 0
  const pct = code.includes('%')
  const text = new Intl.NumberFormat(lang, { useGrouping: code.includes(','), minimumFractionDigits: places, maximumFractionDigits: places })
    .format(Math.abs(pct ? n * 100 : n))
  const at = code.search(/[#0]/)
  const literal = (part: string): string => (part.match(/"([^"]*)"/g) ?? []).map((q) => q.slice(1, -1)).join('')
  const before = literal(code.slice(0, Math.max(at, 0)))
  const after = literal(code.slice(at < 0 ? code.length : at))
  return `${n < 0 ? '-' : ''}${before}${text}${pct ? '%' : ''}${after}`
}

// ---- sheets -----------------------------------------------------------

async function sheet(pkg: Package, part: string, name: string, xf: Style[], strings: string[], tags: boolean, lang: string): Promise<Sheet> {
  const doc = await pkg.xml(part)
  if (!doc) return { name, widths: [], rows: [] }
  const widths: number[] = []
  for (const c of all(doc, 'col')) {
    const w = Number(c.getAttribute('width') ?? 0)
    for (let n = Number(c.getAttribute('min')) - 1; n < Math.min(Number(c.getAttribute('max')), MAX_COLS); n++) widths[n] = w
  }

  interface Raw { value: Value; formula?: string; style: Style }
  const raw = new Map<string, Raw>()
  const heights = new Map<number, number>()
  let maxRow = 0
  let maxCol = 0
  for (const row of all(doc, 'row')) {
    const r = Number(row.getAttribute('r')) - 1
    if (r >= MAX_ROWS) break
    if (row.getAttribute('customHeight') === '1') heights.set(r, Number(row.getAttribute('ht')))
    for (const c of all(row, 'c')) {
      const ref = c.getAttribute('r') ?? ''
      const col = colIndex(ref)
      if (col >= MAX_COLS) continue
      const type = c.getAttribute('t')
      const v = kid(c, 'v')?.textContent ?? null
      const f = kid(c, 'f')?.textContent ?? undefined
      let value: Value = null
      if (type === 's') value = strings[Number(v)] ?? ''
      else if (type === 'inlineStr') value = all(c, 't').map((t) => t.textContent ?? '').join('')
      else if (type === 'str' || type === 'e') value = v
      else if (type === 'b') value = v === '1' ? 'TRUE' : 'FALSE'
      else if (v !== null && v !== '') value = Number(v)
      raw.set(`${col},${r}`, { value, formula: f, style: xf[Number(c.getAttribute('s') ?? 0)] ?? { bold: false, italic: false, border: false } })
      maxRow = Math.max(maxRow, r + 1)
      maxCol = Math.max(maxCol, col + 1)
    }
  }

  // Formulas, computed on demand with a guard against cycles.
  const computed = new Map<string, Value | undefined>()
  const busy = new Set<string>()
  const get: Lookup = (col, row) => {
    const key = `${col},${row}`
    const cell = raw.get(key)
    if (!cell) return null
    if (!cell.formula) return cell.value
    if (computed.has(key)) return computed.get(key) ?? null
    if (busy.has(key)) return null
    busy.add(key)
    const v = evaluate(cell.formula, get)
    busy.delete(key)
    computed.set(key, v)
    return v ?? null
  }

  const covered = new Set<string>()
  const spans = new Map<string, { colspan: number; rowspan: number }>()
  for (const m of all(doc, 'mergeCell')) {
    const [a, b] = (m.getAttribute('ref') ?? '').split(':')
    if (!a || !b) continue
    const c0 = colIndex(a), r0 = rowIndex(a), c1 = Math.min(colIndex(b), MAX_COLS - 1), r1 = Math.min(rowIndex(b), MAX_ROWS - 1)
    spans.set(`${c0},${r0}`, { colspan: c1 - c0 + 1, rowspan: r1 - r0 + 1 })
    for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) if (r !== r0 || c !== c0) covered.add(`${c},${r}`)
  }

  const rows: SheetRow[] = []
  for (let r = 0; r < maxRow; r++) {
    const cells: (SheetCell | null)[] = []
    for (let c = 0; c < maxCol; c++) {
      const key = `${c},${r}`
      if (covered.has(key)) { cells.push(null); continue }
      const cell = raw.get(key)
      const span = spans.get(key) ?? { colspan: 1, rowspan: 1 }
      const style = cell?.style ?? { bold: false, italic: false, border: false }
      let text = ''
      let formula: string | undefined
      let numeric = false
      if (cell?.formula) {
        const v = get(c, r)
        const ok = computed.get(key) !== undefined
        if (ok && typeof v === 'number') { text = formatNumber(v, style.format, lang); numeric = true }
        else if (ok) text = String(v ?? '')
        else formula = `=${cell.formula}`
      } else if (typeof cell?.value === 'number') {
        text = formatNumber(cell.value, style.format, lang)
        numeric = true
      } else text = cell?.value ?? ''
      const runs: Run[] = [{ text }]
      cells.push({
        runs: tags ? markTags(runs) : runs,
        formula,
        bold: style.bold,
        italic: style.italic,
        size: style.size,
        color: style.color,
        fill: style.fill,
        align: style.align,
        border: style.border,
        colspan: span.colspan,
        rowspan: span.rowspan,
        numeric,
      })
    }
    rows.push({ index: r, height: heights.get(r), cells })
  }
  return { name, widths: Array.from({ length: maxCol }, (_, i) => widths[i] ?? 9), rows }
}

/** The workbook's sheets, in order; `tags` marks `{{…}}` for templates. */
export async function preview(pkg: Package, tags: boolean, lang: string): Promise<Sheet[]> {
  const book = await pkg.xml('xl/workbook.xml')
  if (!book) throw new Error('no xl/workbook.xml')
  const rels = await pkg.rels('xl/workbook.xml')
  const xf = await styles(pkg)
  const strings = await sharedStrings(pkg)
  const out: Sheet[] = []
  for (const s of all(book, 'sheet')) {
    if (s.getAttribute('state') === 'hidden' || s.getAttribute('state') === 'veryHidden') continue
    const part = rels.get(s.getAttributeNS(R, 'id') ?? '')
    if (part) out.push(await sheet(pkg, part, s.getAttribute('name') ?? '', xf, strings, tags, lang))
  }
  return out
}
