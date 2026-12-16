<script setup lang="ts">
// A presentation preview (pptx.ts): each slide drawn at its aspect ratio,
// items placed by percentage and text sized in container units, so a slide
// scales with the column like a thumbnail.
import type { Run } from './docx'
import type { Deck, SlideParagraph } from './pptx'

defineProps<{ deck: Deck }>()

function runStyle(r: Run): Record<string, string> {
  const s: Record<string, string> = {}
  if (r.size) s.fontSize = `${r.size}cqw`
  if (r.bold) s.fontWeight = '700'
  if (r.italic) s.fontStyle = 'italic'
  if (r.underline) s.textDecoration = 'underline'
  if (r.color && !r.tag) s.color = r.color
  return s
}

const firstSize = (p: SlideParagraph): string | undefined => {
  const r = p.runs.find((x) => x.size)
  return r?.size ? `${r.size}cqw` : undefined
}
</script>

<template>
  <div class="deck">
    <figure
      v-for="(s, si) in deck.slides"
      :key="si"
      class="slide"
      :style="{ aspectRatio: `${deck.width} / ${deck.height}`, background: s.background ?? '#fff' }"
    >
      <figcaption>{{ si + 1 }}</figcaption>
      <div
        v-for="(it, ii) in s.items"
        :key="ii"
        class="item"
        :class="[it.kind, it.anchor]"
        :style="{
          left: `${it.x}%`, top: `${it.y}%`, width: `${it.w}%`, height: `${it.h}%`,
          background: it.fill,
          border: it.line ? `1px solid ${it.line}` : undefined,
          borderRadius: it.round ? '1.2cqw' : undefined,
        }"
      >
        <img v-if="it.kind === 'image'" :src="it.src" alt="" />
        <template v-else-if="it.kind === 'text'">
          <p
            v-for="(p, pi) in it.paragraphs"
            :key="pi"
            :class="{ bullet: p.bullet }"
            :style="{ textAlign: p.align, fontSize: firstSize(p) }"
          >
            <template v-for="(r, ri) in p.runs" :key="ri">
              <br v-if="r.gap === 'break'" />
              <span v-else :class="{ tag: r.tag }" :style="runStyle(r)">{{ r.text }}</span>
            </template>
          </p>
        </template>
        <table v-else class="tbl">
          <colgroup><col v-for="(w, wi) in it.widths" :key="wi" :style="{ width: `${w}%` }" /></colgroup>
          <tr v-for="(row, ri) in it.rows" :key="ri" :class="{ head: ri === 0 }">
            <td v-for="(cell, ci) in row" :key="ci">
              <p v-for="(p, pi) in cell" :key="pi" :style="{ textAlign: p.align, fontSize: firstSize(p) }">
                <span v-for="(r, rri) in p.runs" :key="rri" :class="{ tag: r.tag }" :style="runStyle(r)">{{ r.text }}</span>
              </p>
            </td>
          </tr>
        </table>
      </div>
    </figure>
  </div>
</template>

<style scoped>
.deck { display: flex; flex-direction: column; gap: 14px; }
.slide {
  position: relative;
  margin: 0;
  container-type: inline-size;
  border-radius: 4px;
  box-shadow: 0 0 0 1px #e3e6ea, 0 6px 16px -10px rgb(0 0 0 / 0.3);
  overflow: hidden;
  color: #1f2328;
  font-size: 2.2cqw;
}
figcaption {
  position: absolute;
  right: 1.2cqw;
  bottom: 0.8cqw;
  font: 500 1.6cqw/1 var(--vp-font-family-mono);
  color: #9aa1ab;
  z-index: 1;
}
.item { position: absolute; display: flex; flex-direction: column; padding: 0.6cqw 1cqw; overflow: hidden; }
.item.middle { justify-content: center; }
.item.bottom { justify-content: flex-end; }
.item.image { padding: 0; }
.item img { width: 100%; height: 100%; object-fit: fill; }
.item p { margin: 0; line-height: 1.2; overflow-wrap: anywhere; }
.item p.bullet::before { content: '•'; margin-right: 0.6em; }
.tbl { width: 100%; border-collapse: collapse; table-layout: fixed; margin: 0; display: table; }
.tbl tr { background: transparent; border: 0; }
.tbl td { border: 1px solid #d8dce2; padding: 0.5cqw 0.8cqw; vertical-align: top; background: transparent; }
.tbl tr.head td { background: #f3f4f6; }
.tag {
  font-family: var(--vp-font-family-mono);
  font-size: 0.82em;
  font-weight: 600;
  color: #b4490a;
  background: #fff1e6;
  border-radius: 0.3cqw;
  padding: 0 0.2em;
  box-decoration-break: clone;
  -webkit-box-decoration-break: clone;
}
</style>
