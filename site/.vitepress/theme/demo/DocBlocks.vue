<script setup lang="ts">
// Renders the blocks of a DOCX preview (docx.ts) as text: tables as
// tables, tags as highlighted chips. Nested for tables inside cells.
import type { Block, Run } from './docx'

defineProps<{ blocks: Block[] }>()

function runStyle(r: Run): Record<string, string> {
  const s: Record<string, string> = {}
  if (r.bold) s.fontWeight = '700'
  if (r.italic) s.fontStyle = 'italic'
  const lines = [r.underline && 'underline', r.strike && 'line-through'].filter(Boolean)
  if (lines.length) s.textDecoration = lines.join(' ')
  if (r.caps) { s.textTransform = 'uppercase'; s.letterSpacing = '0.04em' }
  if (r.color && !r.tag) s.color = r.color
  if (r.size) s.fontSize = `${r.size}em`
  return s
}

const border = (on: boolean): string => (on ? '1px solid #c9ced6' : 'none')
</script>

<template>
  <template v-for="(b, bi) in blocks" :key="bi">
    <p
      v-if="b.kind === 'p'"
      class="dp"
      :style="{
        textAlign: b.align,
        marginTop: `${b.before}em`,
        marginBottom: `${b.after}em`,
        paddingLeft: b.indent ? `${b.indent}em` : undefined,
      }"
    >
      <template v-for="(r, ri) in b.runs" :key="ri">
        <img
          v-if="r.image"
          class="dimg"
          :src="r.image.src"
          :style="{ width: `${r.image.width / 16}em`, height: `${r.image.height / 16}em` }"
          alt=""
        />
        <br v-else-if="r.gap === 'break'" />
        <span v-else-if="r.gap === 'tab'" class="dtab" />
        <span v-else :class="{ tag: r.tag }" :style="runStyle(r)">{{ r.text }}</span>
      </template>
      <span v-if="!b.runs.length" class="empty">&#8203;</span>
    </p>
    <table v-else class="dt">
      <colgroup><col v-for="(w, wi) in b.widths" :key="wi" :style="{ width: `${w}%` }" /></colgroup>
      <tr v-for="(row, ri) in b.rows" :key="ri">
        <td
          v-for="(c, ci) in row"
          :key="ci"
          :colspan="c.colspan"
          :rowspan="c.rowspan"
          :style="{
            background: c.fill,
            borderTop: border(c.borders.top),
            borderBottom: border(c.borders.bottom),
            borderLeft: border(c.borders.left),
            borderRight: border(c.borders.right),
          }"
        >
          <DocBlocks :blocks="c.blocks" />
        </td>
      </tr>
    </table>
  </template>
</template>

<style scoped>
.dp { margin: 0; min-height: 1.35em; line-height: 1.35; overflow-wrap: anywhere; }
.empty { display: inline-block; }
.dtab { display: inline-block; width: 2.5em; }
.dimg { display: inline-block; vertical-align: middle; max-width: 100%; object-fit: contain; image-rendering: pixelated; }
.dt { width: 100%; border-collapse: collapse; table-layout: fixed; margin: 0.15em 0; display: table; overflow: visible; }
.dt td { padding: 0.3em 0.45em; vertical-align: top; border: none; background: transparent; }
.dt tr { background: transparent; border: none; }
.tag {
  font-family: var(--vp-font-family-mono);
  font-size: 0.84em;
  font-weight: 600;
  color: #b4490a;
  background: #fff1e6;
  border-radius: 4px;
  padding: 0.05em 0.25em;
  box-decoration-break: clone;
  -webkit-box-decoration-break: clone;
}
</style>
