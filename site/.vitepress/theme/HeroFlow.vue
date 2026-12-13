<script setup lang="ts">
// Home hero picture: the same page before and after rendering. The template
// on the left holds tags; the PDF on the right has the values, the loop row
// repeated and the layout unchanged. Plain HTML so the text stays sharp in
// both themes; the data is made up.
import { computed } from 'vue'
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
          ['Giấy A4', '360.000 ₫'],
          ['Mực in', '890.000 ₫'],
        ],
        sum: '1.250.000 ₫',
        json: { customer: 'Phạm Thu Lan', items: [['Giấy A4', '360000'], ['Mực in', '890000']], total: '1250000' },
        file: 'hoa-don',
        label: 'Template Word bên trái, file PDF Bloomcast điền từ JSON bên phải, cùng bố cục',
      }
    : {
        title: 'Invoice',
        billTo: 'Bill to',
        total: 'Total',
        number: 'INV-0042',
        customer: 'Lan Pham',
        rows: [
          ['A4 paper', '$36.00'],
          ['Toner', '$89.00'],
        ],
        sum: '$125.00',
        json: { customer: 'Lan Pham', items: [['A4 paper', '36'], ['Toner', '89']], total: '125' },
        file: 'invoice',
        label: 'A Word template on the left and the PDF Bloomcast fills from JSON on the right, same layout',
      },
)

const tag = (name: string): string => `{{${name}}}`
</script>

<template>
  <figure class="hero-flow" role="img" :aria-label="t.label">
    <div class="side" aria-hidden="true">
      <figcaption><span class="badge word">W</span>{{ t.file }}.docx</figcaption>
      <div class="page">
        <div class="head">
          <span class="title">{{ t.title }} <b>{{ tag('number') }}</b></span>
          <span class="logo" />
        </div>
        <p class="line">{{ t.billTo }}: <b>{{ tag('customer') }}</b></p>
        <i class="skel w80" /><i class="skel w60" />
        <div class="table">
          <div class="tr th"><i class="skel w40 dark" /><i class="skel w20 dark" /></div>
          <div class="tr"><b>{{ tag('#each items') }}</b></div>
          <div class="tr"><b>{{ tag('name') }}</b><b>{{ tag('price') }}</b></div>
        </div>
        <div class="total"><span>{{ t.total }}</span><b>{{ tag('total') }}</b></div>
        <i class="skel w70" /><i class="skel w50" />
      </div>
    </div>

    <div class="flow" aria-hidden="true">
      <span class="engine">
        <img :src="withBase('/logo-mark.svg')" alt="" width="20" height="20" />
      </span>
      <svg class="arrow" viewBox="0 0 40 12"><path d="M1 6h35m-5-5 5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" /></svg>
    </div>

    <div class="side out" aria-hidden="true">
      <figcaption><span class="badge pdf">PDF</span>{{ t.file }}.pdf</figcaption>
      <div class="page">
        <div class="head">
          <span class="title">{{ t.title }} {{ t.number }}</span>
          <span class="logo" />
        </div>
        <p class="line">{{ t.billTo }}: <strong>{{ t.customer }}</strong></p>
        <i class="skel w80" /><i class="skel w60" />
        <div class="table">
          <div class="tr th"><i class="skel w40 dark" /><i class="skel w20 dark" /></div>
          <div v-for="r in t.rows" :key="r[0]" class="tr"><span>{{ r[0] }}</span><span>{{ r[1] }}</span></div>
        </div>
        <div class="total"><span>{{ t.total }}</span><strong>{{ t.sum }}</strong></div>
        <i class="skel w70" /><i class="skel w50" />
      </div>
    </div>

    <div class="data" aria-hidden="true">
      <div class="data-bar"><span class="badge js">{ }</span>data.json</div>
      <pre><span class="p">{</span> <span class="k">"number"</span>: <span class="s">"{{ t.number }}"</span>, <span class="k">"customer"</span>: <span class="s">"{{ t.json.customer }}"</span>,
  <span class="k">"items"</span>: [<template v-for="(it, i) in t.json.items" :key="it[0]">{{ i ? ',\n             ' : ' ' }}<span class="p">{</span> <span class="k">"name"</span>: <span class="s">"{{ it[0] }}"</span>, <span class="k">"price"</span>: <span class="n">{{ it[1] }}</span> <span class="p">}</span></template> ],
  <span class="k">"total"</span>: <span class="n">{{ t.json.total }}</span> <span class="p">}</span></pre>
    </div>
  </figure>
</template>

<style scoped>
.hero-flow {
  margin: 0;
  width: 100%;
  max-width: 500px;
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  grid-template-rows: auto auto;
  align-items: center;
  row-gap: 5cqw;
  container-type: inline-size;
  font-family: var(--vp-font-family-base);
  text-align: left;
}

.side { display: flex; flex-direction: column; align-items: center; gap: 3cqw; }

/* A sheet of paper: white in both themes, like the real files. */
.page {
  width: 100%;
  aspect-ratio: 1 / 1.18;
  padding: 3.8cqw 3.6cqw;
  background: #fff;
  color: #1f2328;
  border-radius: 1.6cqw;
  box-shadow: 0 0.6cqw 1.6cqw rgb(0 0 0 / 0.08), 0 4cqw 8cqw -3cqw rgb(0 0 0 / 0.22);
  font-size: 2.55cqw;
  line-height: 1.45;
  display: flex;
  flex-direction: column;
  gap: 1.5cqw;
  overflow: hidden;
}
.dark .page { box-shadow: 0 4cqw 10cqw -3cqw rgb(0 0 0 / 0.85); }

.head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 0.8cqw; }
.title { font-weight: 700; font-size: 2.9cqw; letter-spacing: -0.01em; white-space: nowrap; }
.logo { width: 4cqw; height: 4cqw; border-radius: 1cqw; background: #e8eaee; flex: none; }
.line { margin: 0; }

.skel { display: block; height: 1.2cqw; border-radius: 1cqw; background: #e9ebef; }
.skel.dark { background: #cfd4db; }
.w20 { width: 22%; } .w40 { width: 40%; } .w50 { width: 50%; } .w60 { width: 62%; }
.w70 { width: 72%; } .w80 { width: 86%; }

.table { margin: 0.6cqw 0; border-top: 1px solid #d8dce2; }
.tr {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1cqw;
  padding: 1cqw 0;
  border-bottom: 1px solid #eceef1;
  min-height: 4.4cqw;
}
.tr.th { padding: 1.4cqw 0; }
.total {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding-top: 0.4cqw;
  font-weight: 600;
}

b {
  font: 600 0.88em/1.4 var(--vp-font-family-mono);
  color: #b4490a;
  background: #fff1e6;
  border-radius: 0.7cqw;
  padding: 0 0.7cqw;
  white-space: nowrap;
}

figcaption {
  display: flex;
  align-items: center;
  gap: 1.4cqw;
  font: 2.5cqw/1 var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
}
.badge {
  display: inline-grid;
  place-items: center;
  height: 3.6cqw;
  padding: 0 0.9cqw;
  border-radius: 0.8cqw;
  font: 700 2cqw/1 var(--vp-font-family-base);
  color: #fff;
}
.word { background: #2b5797; }
.pdf { background: #c62828; }

/* Middle: the engine between the two pages. */
.flow {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 1.6cqw;
  align-self: stretch;
  justify-content: center;
  padding: 6cqw 2.6cqw 0;
  color: var(--vp-c-brand-1);
}
.engine {
  display: grid;
  place-items: center;
  width: 9cqw;
  height: 9cqw;
  border-radius: 50%;
  background: var(--vp-c-bg-elv);
  border: 1px solid var(--vp-c-border);
  box-shadow: 0 0 0 1.4cqw var(--vp-c-brand-soft);
}
.engine img { width: 5.2cqw; height: 5.2cqw; }
.engine { position: relative; }
.engine::after {
  content: '';
  position: absolute;
  top: 100%;
  left: 50%;
  height: 40cqw;
  border-left: 1.5px dashed var(--vp-c-brand-1);
  opacity: 0.55;
  margin-top: 1.4cqw;
  z-index: -1;
}

.data {
  grid-column: 1 / -1;
  justify-self: center;
  position: relative;
  z-index: 1;
  width: 86%;
  border-radius: 2cqw;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-elv);
  box-shadow: 0 3cqw 8cqw -3cqw rgb(0 0 0 / 0.3);
  overflow: hidden;
}
.data-bar {
  display: flex;
  align-items: center;
  gap: 1.4cqw;
  padding: 1.3cqw 2.6cqw;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  font: 2.4cqw/1 var(--vp-font-family-mono);
  color: var(--vp-c-text-2);
}
.data pre {
  margin: 0;
  padding: 2cqw 2.8cqw 2.4cqw;
  font: 2.3cqw/1.65 var(--vp-font-family-mono);
  color: var(--vp-c-text-1);
  white-space: pre;
  overflow: hidden;
}
.k { color: var(--vp-c-text-2); }
.s { color: #1f7a4d; }
.dark .s { color: #7ee2a8; }
.n { color: var(--vp-c-brand-1); }
.p { color: var(--vp-c-text-3); }
.js { background: #5b6470; }
.arrow { width: 8cqw; height: auto; }

@media (prefers-reduced-motion: no-preference) {
  .out .page { animation: rise 0.8s cubic-bezier(0.16, 1, 0.3, 1) 0.2s both; }
  @keyframes rise { from { opacity: 0; transform: translateX(-3cqw); } }
}
</style>
