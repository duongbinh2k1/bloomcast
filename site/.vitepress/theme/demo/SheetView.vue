<script setup lang="ts">
// A spreadsheet preview (xlsx.ts): the sheet's grid with column letters
// and row numbers, tabs for the other sheets.
import { ref, watch } from 'vue'
import type { Sheet } from './xlsx'

const props = defineProps<{ sheets: Sheet[] }>()
const current = ref(0)
watch(() => props.sheets, (s) => { if (current.value >= s.length) current.value = 0 })

const letter = (i: number): string => String.fromCharCode(65 + i)
</script>

<template>
  <div class="sv">
    <div class="grid-wrap">
      <table v-if="sheets[current]" class="grid">
        <colgroup>
          <col class="rn" />
          <col v-for="(w, i) in sheets[current].widths" :key="i" :style="{ width: `${Math.max(w, 3) * 7 + 10}px` }" />
        </colgroup>
        <thead>
          <tr><th class="corner" /><th v-for="(_, i) in sheets[current].widths" :key="i">{{ letter(i) }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="row in sheets[current].rows" :key="row.index" :style="{ height: row.height ? `${row.height * 1.33}px` : undefined }">
            <th>{{ row.index + 1 }}</th>
            <template v-for="(c, ci) in row.cells" :key="ci">
              <td
                v-if="c"
                :colspan="c.colspan"
                :rowspan="c.rowspan"
                :class="{ num: c.numeric, bordered: c.border, formula: c.formula }"
                :style="{
                  fontWeight: c.bold ? 700 : undefined,
                  fontStyle: c.italic ? 'italic' : undefined,
                  fontSize: c.size ? `${c.size}em` : undefined,
                  color: c.color,
                  background: c.fill,
                  textAlign: c.align ?? (c.numeric ? 'right' : undefined),
                }"
                :title="c.formula"
              >
                <template v-if="c.formula">{{ c.formula }}</template>
                <template v-else>
                  <span v-for="(r, ri) in c.runs" :key="ri" :class="{ tag: r.tag }">{{ r.text }}</span>
                </template>
              </td>
            </template>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="sheets.length" class="tabs" role="tablist">
      <button
        v-for="(s, i) in sheets"
        :key="i"
        role="tab"
        :aria-selected="i === current"
        :class="{ on: i === current }"
        @click="current = i"
      >{{ s.name }}</button>
    </div>
  </div>
</template>

<style scoped>
.sv { display: flex; flex-direction: column; height: 100%; }
.grid-wrap { flex: 1; overflow: auto; }
.grid { border-collapse: collapse; table-layout: fixed; width: max-content; margin: 0; display: table; font-size: 12px; }
.grid th, .grid td { border: 1px solid #e3e6ea; padding: 3px 6px; line-height: 1.35; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; vertical-align: bottom; }
.grid tr { background: transparent; border: 0; }
.grid thead th, .grid tbody th {
  position: sticky;
  background: #f3f4f6;
  color: #6b7280;
  font: 500 11px/1.2 var(--vp-font-family-base);
  text-align: center;
}
.grid thead th { top: 0; z-index: 1; }
.grid tbody th { left: 0; }
.grid .corner { left: 0; z-index: 2; }
.rn { width: 34px; }
.grid td.bordered { border-color: #9aa1ab; }
.grid td.formula { color: #6b7280; font: italic 11px var(--vp-font-family-mono); }
.num { font-variant-numeric: tabular-nums; }
.tag {
  font-family: var(--vp-font-family-mono);
  font-size: 0.9em;
  font-weight: 600;
  color: #b4490a;
  background: #fff1e6;
  border-radius: 3px;
  padding: 0 0.2em;
}
.tabs { display: flex; gap: 2px; padding: 0 8px; border-top: 1px solid #e3e6ea; background: #f7f8fa; }
.tabs button {
  padding: 5px 12px;
  font-size: 12px;
  color: #6b7280;
  border-bottom: 2px solid transparent;
  cursor: pointer;
}
.tabs button.on { color: #1f7a4d; border-bottom-color: #1f7a4d; background: #fff; font-weight: 600; }
</style>
