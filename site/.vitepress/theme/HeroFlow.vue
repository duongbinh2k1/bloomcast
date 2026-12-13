<script setup lang="ts">
// Home hero picture: a Word template (top left) and its JSON (bottom left)
// flow along two curves into the engine, and the filled PDF comes out on
// the right with the same layout and the loop row repeated. Plain HTML so
// the text stays sharp in both themes; the data is made up. The curves are
// measured from the boxes after mount, so they stay attached at any width.
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useData, withBase } from 'vitepress'

const { lang } = useData()

const t = computed(() =>
  lang.value.startsWith('vi')
    ? {
        title: 'Hóa đơn',
        billTo: 'Khách hàng',
        total: 'Tổng',
        number: 'HD-0042',
        customer: 'Phạm Thu Lan',
        rows: [
          ['Giấy A4', '360.000 ₫', '360000'],
          ['Mực in', '890.000 ₫', '890000'],
        ],
        sum: '1.250.000 ₫',
        rawSum: '1250000',
        file: 'hoa-don',
        label: 'Template Word và dữ liệu JSON được Bloomcast điền thành file PDF cùng bố cục',
      }
    : {
        title: 'Invoice',
        billTo: 'Bill to',
        total: 'Total',
        number: 'INV-0042',
        customer: 'Lan Pham',
        rows: [
          ['A4 paper', '$36.00', '36'],
          ['Toner', '$89.00', '89'],
        ],
        sum: '$125.00',
        rawSum: '125',
        file: 'invoice',
        label: 'A Word template and JSON data filled by Bloomcast into a PDF with the same layout',
      },
)

const tag = (name: string): string => `{{${name}}}`

interface Flow {
  w: number
  h: number
  top: string
  bottom: string
  out: string
  hub: { x: number; y: number }
}

const root = ref<HTMLElement | null>(null)
const tpl = ref<HTMLElement | null>(null)
const data = ref<HTMLElement | null>(null)
const pdf = ref<HTMLElement | null>(null)
const flow = ref<Flow | null>(null)

function measure(): void {
  if (!root.value || !tpl.value || !data.value || !pdf.value) return
  const box = root.value.getBoundingClientRect()
  const a = tpl.value.getBoundingClientRect()
  const b = data.value.getBoundingClientRect()
  const c = pdf.value.getBoundingClientRect()
  const gap = 6
  const x0 = Math.max(a.right, b.right) - box.left + gap
  const x2 = c.left - box.left - gap
  const ya = a.top + a.height / 2 - box.top
  const yb = b.top + b.height / 2 - box.top
  const yc = c.top + c.height / 2 - box.top
  const hx = x0 + (x2 - x0) * 0.4
  const bend = (hx - x0) * 0.75
  const curve = (y: number): string => `M${x0} ${y} C${x0 + bend} ${y} ${hx - bend} ${yc} ${hx} ${yc}`
  flow.value = {
    w: box.width,
    h: box.height,
    top: curve(ya),
    bottom: curve(yb),
    out: `M${hx} ${yc} L${x2} ${yc}`,
    hub: { x: hx, y: yc },
  }
}

let observer: ResizeObserver | undefined
onMounted(() => {
  measure()
  observer = new ResizeObserver(measure)
  if (root.value) observer.observe(root.value)
})
onBeforeUnmount(() => observer?.disconnect())
</script>

<template>
  <figure ref="root" class="hero-flow" role="img" :aria-label="t.label">
    <div class="inputs" aria-hidden="true">
      <div ref="tpl" class="doc">
        <figcaption><span class="badge word">W</span>{{ t.file }}.docx</figcaption>
        <div class="page">
          <div class="head">
            <span class="title">{{ t.title }} <b>{{ tag('number') }}</b></span>
            <span class="logo" />
          </div>
          <p class="line">{{ t.billTo }}: <b>{{ tag('customer') }}</b></p>
          <i class="skel w80" />
          <div class="table">
            <div class="tr"><b>{{ tag('#each items') }}</b></div>
            <div class="tr"><b>{{ tag('name') }}</b><b>{{ tag('price') }}</b></div>
          </div>
          <div class="total"><span>{{ t.total }}</span><b>{{ tag('total') }}</b></div>
        </div>
      </div>

      <div ref="data" class="data">
        <div class="data-bar"><span class="badge js">{ }</span>data.json</div>
        <pre><span class="p">{</span>
  <span class="k">"number"</span>: <span class="s">"{{ t.number }}"</span>,
  <span class="k">"customer"</span>: <span class="s">"{{ t.customer }}"</span>,
  <span class="k">"items"</span>: [<template v-for="(r, i) in t.rows" :key="r[0]">
   <span class="p">{</span><span class="k">"name"</span>: <span class="s">"{{ r[0] }}"</span>, <span class="k">"price"</span>: <span class="n">{{ r[2] }}</span><span class="p">}</span>{{ i < t.rows.length - 1 ? ',' : '' }}</template>
  ],
  <span class="k">"total"</span>: <span class="n">{{ t.rawSum }}</span>
<span class="p">}</span></pre>
      </div>
    </div>

    <div ref="pdf" class="doc out" aria-hidden="true">
      <figcaption><span class="badge pdf">PDF</span>{{ t.file }}.pdf</figcaption>
      <div class="page">
        <div class="head">
          <span class="title">{{ t.title }} {{ t.number }}</span>
          <span class="logo" />
        </div>
        <p class="line">{{ t.billTo }}: <strong>{{ t.customer }}</strong></p>
        <i class="skel w80" />
        <div class="table">
          <div v-for="r in t.rows" :key="r[0]" class="tr"><span>{{ r[0] }}</span><span>{{ r[1] }}</span></div>
        </div>
        <div class="total"><span>{{ t.total }}</span><strong>{{ t.sum }}</strong></div>
      </div>
    </div>

    <svg v-if="flow" class="wires" :viewBox="`0 0 ${flow.w} ${flow.h}`" :width="flow.w" :height="flow.h" aria-hidden="true">
      <defs>
        <marker id="hero-flow-head" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto">
          <path d="M1 1 9 5 1 9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
        </marker>
      </defs>
      <path :d="flow.top" />
      <path :d="flow.bottom" />
      <path :d="flow.out" marker-end="url(#hero-flow-head)" />
    </svg>
    <span v-if="flow" class="hub" :style="{ left: `${flow.hub.x}px`, top: `${flow.hub.y}px` }" aria-hidden="true">
      <img :src="withBase('/logo-mark.svg')" alt="" width="20" height="20" />
    </span>
  </figure>
</template>

<style scoped>
.hero-flow {
  position: relative;
  margin: 0;
  width: 100%;
  max-width: 560px;
  display: grid;
  grid-template-columns: 42% 1fr 35%;
  align-items: center;
  container-type: inline-size;
  font-family: var(--vp-font-family-base);
  text-align: left;
}

.inputs { grid-column: 1; display: flex; flex-direction: column; gap: 5cqw; }
.out { grid-column: 3; }

.doc { display: flex; flex-direction: column; gap: 1.8cqw; }
figcaption {
  display: flex;
  align-items: center;
  gap: 1.4cqw;
  font: 2.3cqw/1 var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
}
.badge {
  display: inline-grid;
  place-items: center;
  height: 3.4cqw;
  padding: 0 0.9cqw;
  border-radius: 0.8cqw;
  font: 700 1.9cqw/1 var(--vp-font-family-base);
  color: #fff;
}
.word { background: #2b5797; }
.pdf { background: #c62828; }
.js { background: #5b6470; }

/* A sheet of paper: white in both themes, like the real files. */
.page {
  padding: 3.4cqw 3.2cqw 3.8cqw;
  background: #fff;
  color: #1f2328;
  border-radius: 1.6cqw;
  box-shadow: 0 0.6cqw 1.6cqw rgb(0 0 0 / 0.08), 0 4cqw 8cqw -3cqw rgb(0 0 0 / 0.22);
  font-size: 2.3cqw;
  line-height: 1.45;
  display: flex;
  flex-direction: column;
  gap: 1.4cqw;
}
.dark .page { box-shadow: 0 4cqw 10cqw -3cqw rgb(0 0 0 / 0.85); }
.head { display: flex; justify-content: space-between; align-items: center; gap: 1cqw; }
.title { font-weight: 700; font-size: 2.7cqw; letter-spacing: -0.01em; white-space: nowrap; }
.logo { width: 3.6cqw; height: 3.6cqw; border-radius: 0.9cqw; background: #e8eaee; flex: none; }
.line { margin: 0; white-space: nowrap; font-size: 2.1cqw; }
.skel { display: block; height: 1.1cqw; border-radius: 1cqw; background: #e9ebef; }
.w80 { width: 80%; }
.table { border-top: 1px solid #d8dce2; }
.tr {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1cqw;
  min-height: 4.6cqw;
  border-bottom: 1px solid #eceef1;
}
.total { display: flex; justify-content: space-between; align-items: center; font-weight: 600; }

b {
  font: 600 0.88em/1.4 var(--vp-font-family-mono);
  color: #b4490a;
  background: #fff1e6;
  border-radius: 0.7cqw;
  padding: 0 0.7cqw;
  white-space: nowrap;
}

.data {
  border-radius: 1.6cqw;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-elv);
  box-shadow: 0 3cqw 8cqw -3cqw rgb(0 0 0 / 0.3);
  overflow: hidden;
}
.data-bar {
  display: flex;
  align-items: center;
  gap: 1.4cqw;
  padding: 1.3cqw 2.4cqw;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  font: 2.3cqw/1 var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
}
.data pre {
  margin: 0;
  padding: 1.8cqw 1.4cqw 2.2cqw 2cqw;
  font: 1.55cqw/1.65 var(--vp-font-family-mono);
  color: var(--vp-c-text-1);
  white-space: pre;
  overflow: hidden;
  background: transparent;
}
.k { color: var(--vp-c-text-2); }
.s { color: #1f7a4d; }
.dark .s { color: #7ee2a8; }
.n { color: var(--vp-c-brand-1); }
.p { color: var(--vp-c-text-3); }

.wires {
  position: absolute;
  inset: 0;
  overflow: visible;
  pointer-events: none;
  color: var(--vp-c-brand-1);
}
.wires path { fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }
.hub {
  position: absolute;
  display: grid;
  place-items: center;
  width: 8.4cqw;
  height: 8.4cqw;
  border-radius: 50%;
  background: var(--vp-c-bg-elv);
  border: 1px solid var(--vp-c-border);
  box-shadow: 0 0 0 1.2cqw var(--vp-c-brand-soft);
  transform: translate(-50%, -50%);
}
.hub img { width: 4.8cqw; height: 4.8cqw; }

@media (prefers-reduced-motion: no-preference) {
  .wires path { stroke-dasharray: 400; animation: draw 1s ease-out both; }
  .out { animation: rise 0.7s cubic-bezier(0.16, 1, 0.3, 1) 0.5s both; }
  @keyframes draw { from { stroke-dashoffset: 400; } to { stroke-dashoffset: 0; } }
  @keyframes rise { from { opacity: 0; transform: translateX(-2cqw); } }
}
</style>
