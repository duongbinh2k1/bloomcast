<script setup lang="ts">
// The playground (docs/en/demo.md): a template (Word, Excel or PowerPoint),
// its JSON and the filled file side by side, rendered live by the WebAssembly build of
// bloomcast-core. Nothing is uploaded: files are read and rendered here.
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useData } from 'vitepress'
import DocBlocks from './DocBlocks.vue'
import SheetView from './SheetView.vue'
import SlidesView from './SlidesView.vue'
import { MIME, kindOf, preview, release, type Kind, type Preview } from './preview'
import invoiceUrl from '@samples/invoice/template.docx?url'
import invoiceData from '@samples/invoice/data.json'
import hoaDonUrl from '@samples/hoa-don/template.docx?url'
import hoaDonData from '@samples/hoa-don/data.json'
import deliveryUrl from '@samples/delivery/template.docx?url'
import deliveryData from '@samples/delivery/data.json'
import phieuUrl from '@samples/phieu-giao-hang/template.docx?url'
import phieuData from '@samples/phieu-giao-hang/data.json'
import salesUrl from '@samples/sales-report/template.xlsx?url'
import salesData from '@samples/sales-report/data.json'
import doanhSoUrl from '@samples/bao-cao-doanh-so/template.xlsx?url'
import doanhSoData from '@samples/bao-cao-doanh-so/data.json'
import updateUrl from '@samples/project-update/template.pptx?url'
import updateData from '@samples/project-update/data.json'
import tienDoUrl from '@samples/bao-cao-du-an/template.pptx?url'
import tienDoData from '@samples/bao-cao-du-an/data.json'

type Wasm = typeof import('@bloomcast/wasm')
type Engine = InstanceType<Wasm['Engine']>
type Template = ReturnType<Engine['compile']>
type Locale = 'en-US' | 'vi-VN'

interface Diagnostic {
  code: string
  message: string
  location?: { part?: string; paragraph?: number; table?: number; snippet?: string; pointer?: string }
}

interface Sample { id: string; label: string; file: string; kind: Kind; url: string; data: unknown }

const { lang } = useData()
const vi = computed(() => lang.value.startsWith('vi'))
const t = computed(() => vi.value
  ? {
      template: 'Template', data: 'Dữ liệu', result: 'Kết quả', own: 'Mở file của bạn',
      drop: 'Thả file .docx, .xlsx hoặc .pptx vào đây', strict: 'Chặt chẽ', download: 'Tải',
      loading: 'Đang tải engine…', clean: 'Template không có lỗi', rendered: 'Đã render trong',
      warnings: 'cảnh báo', badJson: 'JSON chưa hợp lệ', fill: 'Điền khung từ schema',
      schema: 'Dữ liệu template cần (JSON Schema)', privacy: 'Chạy bằng WebAssembly ngay trong trình duyệt. File của bạn không được tải lên đâu cả.',
      noWasm: 'Bản WebAssembly chưa được build cho trang này.', samples: 'Mẫu', errors: 'Template có lỗi',
      strictHint: 'Thiếu trường hay sai kiểu dữ liệu thì báo lỗi thay vì cảnh báo',
      pdf: 'Cần PDF? Dùng server hoặc Python, xem', pdfLink: 'Xuất PDF',
    }
  : {
      template: 'Template', data: 'Data', result: 'Result', own: 'Open your file',
      drop: 'Drop a .docx, .xlsx or .pptx here', strict: 'Strict', download: 'Download',
      loading: 'Loading the engine…', clean: 'Template is clean', rendered: 'Rendered in',
      warnings: 'warnings', badJson: 'Not valid JSON yet', fill: 'Fill placeholders from the schema',
      schema: 'Data the template expects (JSON Schema)', privacy: 'Runs in WebAssembly in your browser. Your files are never uploaded.',
      noWasm: 'The WebAssembly build is missing from this site build.', samples: 'Samples', errors: 'Template has errors',
      strictHint: 'Missing fields and wrong types are errors instead of warnings',
      pdf: 'Need a PDF? Use the server or Python, see', pdfLink: 'PDF output',
    })

// Samples in the page's language (site/samples/, made-up data).
const samples = computed<Sample[]>(() => vi.value
  ? [
      { id: 'hoa-don', label: 'Hóa đơn', file: 'hoa-don', kind: 'docx', url: hoaDonUrl, data: hoaDonData },
      { id: 'phieu-giao-hang', label: 'Phiếu giao hàng có QR', file: 'phieu-giao-hang', kind: 'docx', url: phieuUrl, data: phieuData },
      { id: 'bao-cao-doanh-so', label: 'Báo cáo doanh số', file: 'bao-cao-doanh-so', kind: 'xlsx', url: doanhSoUrl, data: doanhSoData },
      { id: 'bao-cao-du-an', label: 'Báo cáo dự án', file: 'bao-cao-du-an', kind: 'pptx', url: tienDoUrl, data: tienDoData },
    ]
  : [
      { id: 'invoice', label: 'Invoice', file: 'invoice', kind: 'docx', url: invoiceUrl, data: invoiceData },
      { id: 'delivery', label: 'Delivery note with QR', file: 'delivery-note', kind: 'docx', url: deliveryUrl, data: deliveryData },
      { id: 'sales-report', label: 'Sales report', file: 'sales-report', kind: 'xlsx', url: salesUrl, data: salesData },
      { id: 'project-update', label: 'Project update', file: 'project-update', kind: 'pptx', url: updateUrl, data: updateData },
    ])

const wasm = shallowRef<Wasm | null>(null)
const failed = ref('')
const active = ref('')
const fileName = ref('')
const bytes = shallowRef<Uint8Array | null>(null)
const dataText = ref('{}')
// Numbers, money and dates print in the page's language (en-US or vi-VN).
const locale = computed<Locale>(() => (vi.value ? 'vi-VN' : 'en-US'))
const strict = ref(false)
const tplPreview = shallowRef<Preview | null>(null)
const outPreview = shallowRef<Preview | null>(null)
// The template's kind: the result is the same kind of file.
const kind = computed<Kind>(() => (bytes.value && kindOf(bytes.value)) || 'docx')
const BADGE: Record<Kind, string> = { docx: 'W', xlsx: 'X', pptx: 'P' }
const stem = computed(() => fileName.value.replace(/\.(docx|xlsx|pptx)$/i, '') || 'document')
const output = shallowRef<Uint8Array | null>(null)
const templateDiags = ref<Diagnostic[]>([])
const renderDiags = ref<Diagnostic[]>([])
const templateOk = ref(true)
const jsonError = ref('')
const renderError = ref('')
const millis = ref<number | null>(null)
const schema = ref('')
const dragging = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)

let compiled: Template | null = null

function errorOf(e: unknown): { message: string; diagnostics: Diagnostic[] } {
  const err = e as { message?: string; diagnostics?: Diagnostic[] }
  return { message: err?.message ?? String(e), diagnostics: err?.diagnostics ?? [] }
}

function compile(): void {
  compiled?.free()
  compiled = null
  schema.value = ''
  if (!wasm.value || !bytes.value) return
  const engine = new wasm.value.Engine({ locale: locale.value, strict: strict.value })
  try {
    const report = engine.lint(bytes.value) as { ok: boolean; errors: Diagnostic[]; warnings: Diagnostic[] }
    templateOk.value = report.ok
    templateDiags.value = [...report.errors, ...report.warnings]
    if (report.ok) {
      compiled = engine.compile(bytes.value)
      schema.value = JSON.stringify(compiled.schema(), null, 2)
    }
  } catch (e) {
    const { message, diagnostics } = errorOf(e)
    templateOk.value = false
    templateDiags.value = diagnostics.length ? diagnostics : [{ code: 'E', message }]
  } finally {
    engine.free()
  }
  render()
}

let renderToken = 0
async function render(): Promise<void> {
  const token = ++renderToken
  renderError.value = ''
  if (!compiled) { setOutput(null); return }
  let data: unknown
  try {
    data = JSON.parse(dataText.value || '{}')
    jsonError.value = ''
  } catch (e) {
    jsonError.value = errorOf(e).message
    return
  }
  try {
    const start = performance.now()
    const { docx, warnings } = compiled.renderWithReport(data) as { docx: Uint8Array; warnings: Diagnostic[] }
    millis.value = performance.now() - start
    renderDiags.value = warnings
    const next = await preview(docx, false, locale.value)
    if (token !== renderToken) { release(next); return }
    output.value = docx
    setOutput(next)
  } catch (e) {
    const { message, diagnostics } = errorOf(e)
    renderError.value = message
    renderDiags.value = diagnostics
    millis.value = null
  }
}

function setOutput(p: Preview | null): void {
  release(outPreview.value)
  outPreview.value = p
  if (!p) output.value = null
}

async function loadBytes(data: Uint8Array, name: string, token: number): Promise<void> {
  bytes.value = data
  fileName.value = name
  release(tplPreview.value)
  tplPreview.value = null
  compile()
  try {
    const next = await preview(data, true, locale.value)
    if (token !== loadToken) { release(next); return }
    tplPreview.value = next
  } catch {
    tplPreview.value = null
  }
}

// Bumped on each sample or file chosen: a slower load that finishes after a
// later choice is dropped instead of replacing it.
let loadToken = 0

async function choose(s: Sample): Promise<void> {
  const token = ++loadToken
  active.value = s.id
  const res = await fetch(s.url)
  const data = new Uint8Array(await res.arrayBuffer())
  if (token !== loadToken) return
  dataText.value = JSON.stringify(s.data, null, 2)
  await loadBytes(data, `${s.file}.${s.kind}`, token)
}

async function openFile(file: File | undefined): Promise<void> {
  if (!file) return
  const token = ++loadToken
  active.value = ''
  const data = new Uint8Array(await file.arrayBuffer())
  if (token !== loadToken) return
  await loadBytes(data, file.name, token)
  if (token !== loadToken) return
  if (compiled) dataText.value = JSON.stringify(placeholder(JSON.parse(schema.value)), null, 2)
  render()
}

function onDrop(e: DragEvent): void {
  dragging.value = false
  openFile(e.dataTransfer?.files[0])
}

/** Placeholder data from the schema: every field, one item per list. */
function placeholder(s: Record<string, any>, key?: string): unknown {
  const types: string[] = [].concat(s.type ?? [])
  if (s.anyOf && s.properties?.data) return null
  if (types.includes('object') && s.properties) {
    return Object.fromEntries(Object.entries(s.properties).map(([k, v]) => [k, placeholder(v as Record<string, any>, k)]))
  }
  if (types.includes('array')) return [placeholder(s.items ?? {}, key)]
  if (types.includes('boolean') && !types.includes('string')) return true
  if (types.includes('number') && types.includes('string') && s.pattern) return 1234567
  if (types.includes('string') && String(s.description ?? '').startsWith('A date')) return '2026-12-31'
  return `‹${key ?? 'value'}›`
}

function fillFromSchema(): void {
  if (!schema.value) return
  dataText.value = JSON.stringify(placeholder(JSON.parse(schema.value)), null, 2)
}

function download(): void {
  if (!output.value) return
  const blob = new Blob([output.value], { type: MIME[kind.value] })
  const url = URL.createObjectURL(blob)
  Object.assign(document.createElement('a'), { href: url, download: `${stem.value}-filled.${kind.value}` }).click()
  setTimeout(() => URL.revokeObjectURL(url), 10_000)
}

function where(d: Diagnostic): string {
  const l = d.location
  if (!l) return ''
  return [l.pointer, l.part, l.table ? `table ${l.table}` : '', l.paragraph ? `¶ ${l.paragraph}` : '', l.snippet]
    .filter(Boolean).join(' · ')
}

let timer: ReturnType<typeof setTimeout> | undefined
watch(dataText, () => {
  clearTimeout(timer)
  timer = setTimeout(render, 150)
})
watch([locale, strict], compile)

const status = computed(() => {
  if (failed.value) return { tone: 'bad', text: failed.value }
  if (!wasm.value) return { tone: 'idle', text: t.value.loading }
  if (!templateOk.value) return { tone: 'bad', text: t.value.errors }
  if (jsonError.value) return { tone: 'warn', text: t.value.badJson }
  if (renderError.value) return { tone: 'bad', text: renderError.value }
  if (millis.value === null) return { tone: 'idle', text: '' }
  const n = renderDiags.value.length + templateDiags.value.length
  const time = millis.value < 1 ? millis.value.toFixed(2) : millis.value.toFixed(1)
  return { tone: n ? 'warn' : 'ok', text: `${t.value.rendered} ${time} ms${n ? ` · ${n} ${t.value.warnings}` : ''}` }
})

const diagnostics = computed(() => [...templateDiags.value, ...renderDiags.value])
const dataLines = computed(() => dataText.value.split('\n'))
const lines = computed(() => dataLines.value.length)
/** The textarea is as wide as its longest line, so the frame around it is the
 *  only thing that scrolls, in both directions. */
const cols = computed(() => Math.max(20, ...dataLines.value.map((l) => l.length)) + 2)

onMounted(async () => {
  // The first sample loads while the engine does; a sample picked meanwhile
  // wins, and the engine compiles whatever is loaded once it is ready.
  choose(samples.value[0])
  try {
    const mod = await import('@bloomcast/wasm')
    await mod.default()
    wasm.value = mod
    compile()
  } catch {
    failed.value = t.value.noWasm
  }
})

onBeforeUnmount(() => {
  clearTimeout(timer)
  compiled?.free()
  release(tplPreview.value)
  release(outPreview.value)
})
</script>

<template>
  <div class="pg">
    <div class="bar">
      <div class="samples" role="tablist" :aria-label="t.samples">
        <button
          v-for="s in samples"
          :key="s.id"
          role="tab"
          :aria-selected="active === s.id"
          :class="{ on: active === s.id }"
          @click="choose(s)"
        ><span class="mini" :class="`b-${s.kind}`">{{ BADGE[s.kind] }}</span>{{ s.label }}</button>
        <button class="own" :class="{ on: !active && fileName }" @click="fileInput?.click()">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 11V3m0 0L5 6m3-3 3 3M3 13h10" /></svg>
          {{ !active && fileName ? fileName : t.own }}
        </button>
        <input ref="fileInput" type="file" accept=".docx,.xlsx,.pptx" hidden @change="openFile(($event.target as HTMLInputElement).files?.[0])" />
      </div>
      <div class="opts">
        <button class="switch" role="switch" :aria-checked="strict" :title="t.strictHint" @click="strict = !strict">
          <span class="track"><span class="knob" /></span>{{ t.strict }}
        </button>
      </div>
    </div>

    <div
      class="bench"
      :class="{ dragging }"
      @dragover.prevent="dragging = true"
      @dragleave.self="dragging = false"
      @drop.prevent="onDrop"
    >
      <section class="col">
        <header class="cap"><span class="badge" :class="`b-${kind}`">{{ BADGE[kind] }}</span>{{ fileName || 'template.docx' }}<span class="label">{{ t.template }}</span></header>
        <div class="sheet" :class="tplPreview?.kind">
          <div class="ink">
            <DocBlocks v-if="tplPreview?.kind === 'docx'" :blocks="tplPreview.blocks" />
            <SheetView v-else-if="tplPreview?.kind === 'xlsx'" :sheets="tplPreview.sheets" />
            <SlidesView v-else-if="tplPreview?.kind === 'pptx'" :deck="tplPreview.deck" />
            <div v-else class="ghost"><i /><i /><i class="short" /></div>
          </div>
        </div>
      </section>

      <div class="wire" aria-hidden="true"><span /></div>

      <section class="col">
        <header class="cap"><span class="badge js">{ }</span>data.json<span class="label">{{ t.data }}</span></header>
        <div class="editor" :class="{ invalid: jsonError }">
          <div class="gutter" aria-hidden="true"><span v-for="n in lines" :key="n">{{ n }}</span></div>
          <textarea v-model="dataText" :rows="lines" :cols="cols" wrap="off" spellcheck="false" autocapitalize="off" autocomplete="off" :aria-label="t.data" />
        </div>
        <p v-if="jsonError" class="json-error">{{ jsonError }}</p>
        <div class="tools">
          <button class="link" :disabled="!schema" @click="fillFromSchema">{{ t.fill }}</button>
        </div>
        <details v-if="schema" class="schema">
          <summary>{{ t.schema }}</summary>
          <pre>{{ schema }}</pre>
        </details>
      </section>

      <div class="wire" aria-hidden="true"><span /></div>

      <section class="col">
        <header class="cap">
          <span class="badge" :class="`b-${kind}`">{{ kind.toUpperCase() }}</span>{{ stem }}-filled.{{ kind }}
          <span class="label">{{ t.result }}</span>
        </header>
        <div class="sheet result" :class="[outPreview?.kind, { stale: jsonError || renderError }]">
          <div class="ink">
            <DocBlocks v-if="outPreview?.kind === 'docx'" :blocks="outPreview.blocks" />
            <SheetView v-else-if="outPreview?.kind === 'xlsx'" :sheets="outPreview.sheets" />
            <SlidesView v-else-if="outPreview?.kind === 'pptx'" :deck="outPreview.deck" />
            <div v-else class="ghost"><i /><i /><i class="short" /></div>
          </div>
        </div>
        <div class="tools">
          <button class="primary" :disabled="!output" @click="download">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3v8m0 0 3-3m-3 3L5 8M3 13h10" /></svg>
            {{ t.download }} {{ kind.toUpperCase() }}
          </button>
        </div>
      </section>

      <div v-if="dragging" class="dropzone">{{ t.drop }}</div>
    </div>

    <footer class="status">
      <span class="dot" :class="status.tone" />
      <span class="msg">{{ status.text }}</span>
      <span class="privacy">{{ t.privacy }}</span>
    </footer>

    <ul v-if="diagnostics.length" class="diags">
      <li v-for="(d, i) in diagnostics" :key="i" :class="d.code[0]">
        <code>{{ d.code }}</code>
        <span>{{ d.message }}</span>
        <small v-if="where(d)">{{ where(d) }}</small>
      </li>
    </ul>

    <p class="note">{{ t.pdf }} <a :href="vi ? '../vi/guide/pdf' : '../en/guide/pdf'">{{ t.pdfLink }}</a>.</p>
  </div>
</template>

<style scoped>
.pg { --sheet-font: Carlito, Calibri, 'Segoe UI', ui-sans-serif, system-ui, sans-serif; }

/* ---- top bar ---- */
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px 20px;
  margin-bottom: 20px;
}
.samples { display: flex; flex-wrap: wrap; gap: 6px; }
.samples button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 34px;
  padding: 0 14px;
  border-radius: 999px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-2);
  font-size: 13.5px;
  font-weight: 500;
  transition: border-color 0.15s, color 0.15s, background 0.15s;
}
.samples button, .switch { cursor: pointer; }
.samples button:hover { color: var(--vp-c-text-1); border-color: var(--vp-c-text-3); }
.samples button.on { color: var(--vp-c-brand-1); border-color: var(--vp-c-brand-1); background: var(--vp-c-brand-soft); }
.samples .own { border-style: dashed; max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.samples svg, .primary svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; flex: none; }
.samples button:focus-visible, .primary:focus-visible, .link:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 2px;
}

.opts { display: flex; align-items: center; gap: 14px; font-size: 13.5px; color: var(--vp-c-text-2); }
.switch {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 34px;
  font-size: 13.5px;
  font-weight: 500;
  color: var(--vp-c-text-2);
}
.switch:hover { color: var(--vp-c-text-1); }
.track {
  position: relative;
  width: 32px;
  height: 18px;
  border-radius: 999px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-soft);
  transition: background 0.15s, border-color 0.15s;
}
.knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 12px;
  height: 12px;
  border-radius: 50%;
  background: var(--vp-c-text-3);
  transition: transform 0.18s cubic-bezier(0.16, 1, 0.3, 1), background 0.15s;
}
.switch[aria-checked='true'] .track { background: var(--vp-c-brand-3); border-color: var(--vp-c-brand-3); }
.switch[aria-checked='true'] .knob { transform: translateX(14px); background: #fff; }
.switch:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 2px; }

/* ---- bench: template → data → result ---- */
.bench {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 28px minmax(0, 0.86fr) 28px minmax(0, 1fr);
  align-items: start;
}
.col { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
.cap {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 22px;
  font: 12.5px/1.2 var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
  white-space: nowrap;
  overflow: hidden;
}
.cap .label {
  margin-left: auto;
  font: 600 11px/1 var(--vp-font-family-base);
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--vp-c-text-3);
}
.badge {
  display: inline-grid;
  place-items: center;
  height: 18px;
  padding: 0 5px;
  border-radius: 4px;
  font: 700 10.5px/1 var(--vp-font-family-base);
  color: #fff;
  flex: none;
}
.b-docx { background: #2b5797; }
.b-xlsx { background: #1f7a4d; }
.b-pptx { background: #c4462a; }
.js { background: #5b6470; }
.mini {
  display: inline-grid;
  place-items: center;
  width: 16px;
  height: 16px;
  border-radius: 3px;
  font: 700 9.5px/1 var(--vp-font-family-base);
  color: #fff;
  flex: none;
}
/* Spreadsheets fill the sheet edge to edge; slides sit on a grey desk. */
.sheet.xlsx { padding: 0; overflow: hidden; }
.sheet.xlsx .ink { height: 100%; }
.sheet.pptx { background: #eef0f3; padding: 18px; }
.dark .sheet.pptx { background: #0f1217; }

/* A sheet of paper. In the dark theme the sheet turns dark and its ink is
   inverted with the hue kept (rotated back), so the file's own colours,
   borders and fills still read; pictures are turned back to their colours. */
.sheet {
  height: 560px;
  overflow: auto;
  padding: 26px 26px 34px;
  background: #fff;
  color: #1f2328;
  border-radius: 10px;
  box-shadow: 0 1px 2px rgb(0 0 0 / 0.06), 0 18px 40px -22px rgb(0 0 0 / 0.35);
  font-family: var(--sheet-font);
  font-size: 13px;
  scrollbar-width: thin;
}
.dark .sheet {
  background: #14181e;
  box-shadow: 0 0 0 1px var(--vp-c-border), 0 24px 60px -24px rgb(0 0 0 / 0.9);
}
.dark .ink { filter: invert(0.9) hue-rotate(180deg); }
.dark .ink :deep(img) { filter: invert(1) hue-rotate(180deg); }
/* Slides keep their own colours, like pictures: inverting a dark slide
   would light it up. */
.dark .sheet.pptx .ink, .dark .sheet.pptx .ink :deep(img) { filter: none; }
.sheet.result { transition: opacity 0.2s; }
.sheet.stale { opacity: 0.55; }
.ghost { display: flex; flex-direction: column; gap: 12px; padding-top: 8px; }
.ghost i { display: block; height: 10px; border-radius: 6px; background: #eef0f3; }
.ghost .short { width: 55%; }

.editor {
  position: relative;
  display: flex;
  height: 560px;
  border-radius: 10px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-alt);
  overflow: auto;
  transition: border-color 0.15s, box-shadow 0.15s;
}
.editor:focus-within { border-color: var(--vp-c-brand-1); box-shadow: 0 0 0 3px var(--vp-c-brand-soft); }
.editor.invalid { border-color: #d4a72c; }
.gutter {
  display: flex;
  flex-direction: column;
  padding: 14px 8px 14px 12px;
  min-height: 100%;
  height: max-content;
  font: 12.5px/1.6 var(--vp-font-family-mono);
  color: var(--vp-c-text-3);
  text-align: right;
  user-select: none;
  border-right: 1px solid var(--vp-c-divider);
  position: sticky;
  left: 0;
  background: var(--vp-c-bg-alt);
}
.editor textarea {
  padding: 14px 14px 14px 12px;
  border: 0;
  outline: 0;
  resize: none;
  background: transparent;
  color: var(--vp-c-text-1);
  font: 12.5px/1.6 var(--vp-font-family-mono);
  white-space: pre;
  overflow: hidden;
  flex: 1 0 auto;
  align-self: flex-start; /* its rows set the height, not the frame */
  min-height: 100%;
  tab-size: 2;
}
.json-error { margin: 0; font: 12px/1.4 var(--vp-font-family-mono); color: #9a6700; }
.dark .json-error { color: #d4a72c; }

.tools { display: flex; justify-content: flex-end; min-height: 36px; align-items: center; }
.col:nth-child(3) .tools { justify-content: flex-start; }
.col:nth-child(5) .tools { justify-content: flex-start; }
.link {
  padding: 0;
  font-size: 13px;
  color: var(--vp-c-brand-1);
  background: none;
  border: 0;
  cursor: pointer;
}
.link:hover { text-decoration: underline; text-underline-offset: 3px; }
.link:disabled { color: var(--vp-c-text-3); cursor: default; text-decoration: none; }
.primary {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 16px;
  border-radius: 8px;
  background: var(--vp-c-brand-3);
  color: #fff;
  font-size: 13.5px;
  font-weight: 600;
  transition: background 0.15s, transform 0.1s;
}
.primary:hover { background: var(--vp-c-brand-2); }
.primary:active { transform: translateY(1px); }
.primary:disabled { background: var(--vp-c-bg-soft); color: var(--vp-c-text-3); cursor: default; }

.schema { font-size: 13px; color: var(--vp-c-text-2); }
.schema summary { cursor: pointer; }
.schema pre {
  max-height: 260px;
  overflow: auto;
  margin: 8px 0 0;
  padding: 12px;
  border-radius: 8px;
  background: var(--vp-c-bg-alt);
  border: 1px solid var(--vp-c-divider);
  font: 12px/1.5 var(--vp-font-family-mono);
}

/* The flow between columns: a thin ember line with an arrowhead. */
.wire { position: relative; height: 560px; margin-top: 32px; }
.wire span {
  position: absolute;
  top: 50%;
  left: 5px;
  right: 5px;
  height: 1.5px;
  background: var(--vp-c-brand-1);
  opacity: 0.8;
}
.wire span::after {
  content: '';
  position: absolute;
  right: -1px;
  top: -3.5px;
  width: 7px;
  height: 7px;
  border-top: 1.5px solid var(--vp-c-brand-1);
  border-right: 1.5px solid var(--vp-c-brand-1);
  transform: rotate(45deg);
}

.dropzone {
  position: absolute;
  inset: -10px;
  display: grid;
  place-items: center;
  border: 2px dashed var(--vp-c-brand-1);
  border-radius: 14px;
  background: color-mix(in srgb, var(--vp-c-bg) 82%, transparent);
  backdrop-filter: blur(2px);
  font-weight: 600;
  color: var(--vp-c-brand-1);
  pointer-events: none;
}

/* ---- status and diagnostics ---- */
.status {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 10px;
  margin-top: 18px;
  padding-top: 14px;
  border-top: 1px solid var(--vp-c-divider);
  font-size: 13px;
  color: var(--vp-c-text-2);
}
.dot { width: 8px; height: 8px; border-radius: 50%; background: var(--vp-c-text-3); flex: none; }
.dot.ok { background: #2da44e; }
.dot.warn { background: #d4a72c; }
.dot.bad { background: #cf222e; }
.msg { font-variant-numeric: tabular-nums; color: var(--vp-c-text-1); font-weight: 500; }
.privacy { margin-left: auto; color: var(--vp-c-text-3); }

.diags { list-style: none; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
.diags li {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 2px 10px;
  padding: 8px 12px;
  border-radius: 8px;
  border-left: 3px solid #d4a72c;
  background: var(--vp-c-bg-alt);
  font-size: 13px;
}
.diags li.E { border-left-color: #cf222e; }
.diags code { font: 600 12px var(--vp-font-family-mono); color: var(--vp-c-text-1); background: none; padding: 0; }
.diags small { grid-column: 2; color: var(--vp-c-text-3); font-family: var(--vp-font-family-mono); font-size: 11.5px; }
.note { margin-top: 20px; font-size: 13px; color: var(--vp-c-text-3); }
.note a { color: var(--vp-c-brand-1); }

@media (max-width: 1100px) {
  .bench { grid-template-columns: minmax(0, 1fr); gap: 22px; }
  .wire { display: none; }
  .sheet, .editor { height: 420px; }
}
@media (prefers-reduced-motion: reduce) {
  * { transition: none !important; }
}
</style>
