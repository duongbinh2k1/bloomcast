import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig, type DefaultTheme } from 'vitepress'

// The site reads docs/ in place, as Bloomery's does: docs/en is canonical,
// docs/vi mirrors it, ADRs and the roadmap are English only.
const docs = fileURLToPath(new URL('../../docs', import.meta.url))
// Pages under docs/ sit outside this package, so imports the compiled
// pages make (vue, vue/server-renderer) are pointed at its node_modules.
const vueDir = fileURLToPath(new URL('../node_modules/vue', import.meta.url))
const root = fileURLToPath(new URL('../..', import.meta.url))
// The playground (docs/en/demo.md) loads the WASM build of bloomcast-core;
// without it (a docs-only build) a stub makes the page say so.
const wasmPkg = `${root}/bindings/wasm/pkg/web/bloomcast.js`
const wasm = existsSync(wasmPkg) ? wasmPkg : fileURLToPath(new URL('theme/demo/wasm-missing.ts', import.meta.url))
const repo = 'https://github.com/duongbinh2k1/bloomcast'
const base = process.env.SITE_BASE ?? '/bloomcast/'

// adrs lists docs/adr/NNNN-*.md with the title from each file's heading.
function adrs(): DefaultTheme.SidebarItem[] {
  return readdirSync(`${docs}/adr`)
    .filter((f) => /^\d{4}-.+\.md$/.test(f) && !f.startsWith('0000-'))
    .sort()
    .map((f) => {
      const heading = readFileSync(`${docs}/adr/${f}`, 'utf8').split('\n', 1)[0]
      return { text: heading.replace(/^#\s*/, '').replace(' — ', ' '), link: `/adr/${f.replace(/\.md$/, '')}` }
    })
}

function sidebar(lang: 'en' | 'vi'): DefaultTheme.Sidebar {
  const t = lang === 'en'
    ? { start: 'Getting started', overview: 'Overview', compare: 'Why Bloomcast, and how it compares', guides: 'Guides', ref: 'Reference', design: 'Design', testing: 'Testing and fidelity', notes: 'Research notes', roadmap: 'Roadmap', adrs: 'Decisions (ADRs)' }
    : { start: 'Bắt đầu', overview: 'Tổng quan', compare: 'Vì sao có Bloomcast, và so sánh', guides: 'Hướng dẫn', ref: 'Tham khảo', design: 'Thiết kế', testing: 'Kiểm thử và độ trung thực', notes: 'Ghi chú nghiên cứu', roadmap: 'Lộ trình (tiếng Anh)', adrs: 'Quyết định kiến trúc (ADR, tiếng Anh)' }
  const guide = lang === 'en'
    ? [['quickstart', 'Quickstart'], ['templates', 'Template syntax'], ['api', 'API and SDKs'], ['pdf', 'PDF output']]
    : [['quickstart', 'Bắt đầu nhanh'], ['templates', 'Cú pháp template'], ['api', 'API và SDK'], ['pdf', 'Xuất PDF']]
  const notes = lang === 'en'
    ? [['office2pdf', 'office2pdf'], ['docx-handlebars', 'docx-handlebars'], ['template-survey', 'Real templates']]
    : [['office2pdf', 'office2pdf'], ['docx-handlebars', 'docx-handlebars'], ['template-survey', 'Template thật']]
  return [
    { text: t.start, items: [
      { text: t.overview, link: `/${lang}/` },
      { text: t.compare, link: `/${lang}/comparison` },
    ] },
    { text: t.guides, items: guide.map(([f, text]) => ({ text, link: `/${lang}/guide/${f}` })) },
    { text: t.ref, items: [
      { text: t.design, link: `/${lang}/DESIGN` },
      { text: t.testing, link: `/${lang}/testing` },
      { text: t.roadmap, link: '/ROADMAP' },
      { text: t.adrs, collapsed: true, items: adrs() },
    ] },
    { text: t.notes, collapsed: true, items: notes.map(([f, text]) => ({ text, link: `/${lang}/notes/${f}` })) },
  ]
}

const sidebarEn = sidebar('en')

export default defineConfig({
  title: 'Bloomcast',
  description: 'Fill Office templates with JSON, formatting intact.',
  srcDir: docs,
  base,
  cleanUrls: true,
  // Guides show addresses of a local server; every other link must resolve.
  ignoreDeadLinks: 'localhostLinks',
  lastUpdated: true,
  srcExclude: ['adr/0000-template.md'],
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: `${base}logo-mark.svg` }]],
  vite: {
    publicDir: `${docs}/assets`,
    resolve: {
      alias: [
        { find: /^vue(\/.*)?$/, replacement: `${vueDir}$1` },
        { find: /^@bloomcast\/wasm$/, replacement: wasm },
        { find: /^@samples\//, replacement: `${root}/site/samples/` },
        { find: /^@fixtures\//, replacement: `${root}/fixtures/` },
      ],
    },
    server: { fs: { allow: [root] } },
  },
  markdown: {
    theme: { light: 'github-light', dark: 'github-dark' },
    // Docs are plain Markdown read on GitHub too: `{{name}}` in inline code
    // is a template tag, not a Vue expression.
    config: (md) => {
      const inline = md.renderer.rules.code_inline!
      md.renderer.rules.code_inline = (tokens, idx, opts, env, self) =>
        inline(tokens, idx, opts, env, self).replace(/^<code/, '<code v-pre')
    },
  },
  locales: {
    root: {
      label: 'English', lang: 'en', link: '/en/',
      themeConfig: {
        nav: [
          { text: 'Playground', link: '/en/demo' },
          { text: 'Quickstart', link: '/en/guide/quickstart' },
          { text: 'Templates', link: '/en/guide/templates' },
          { text: 'API', link: '/en/guide/api' },
          { text: 'Design', link: '/en/DESIGN' },
          { text: 'Compare', link: '/en/comparison' },
        ],
        editLink: { pattern: `${repo}/edit/main/docs/:path`, text: 'Edit this page on GitHub' },
      },
    },
    vi: {
      label: 'Tiếng Việt', lang: 'vi', link: '/vi/',
      themeConfig: {
        nav: [
          { text: 'Dùng thử', link: '/vi/demo' },
          { text: 'Bắt đầu nhanh', link: '/vi/guide/quickstart' },
          { text: 'Template', link: '/vi/guide/templates' },
          { text: 'API', link: '/vi/guide/api' },
          { text: 'Thiết kế', link: '/vi/DESIGN' },
          { text: 'So sánh', link: '/vi/comparison' },
        ],
        editLink: { pattern: `${repo}/edit/main/docs/:path`, text: 'Sửa trang này trên GitHub' },
        outline: { label: 'Trên trang này' },
        docFooter: { prev: 'Trang trước', next: 'Trang sau' },
        lastUpdated: { text: 'Cập nhật lần cuối' },
        darkModeSwitchLabel: 'Giao diện',
        sidebarMenuLabel: 'Mục lục',
        returnToTopLabel: 'Lên đầu trang',
        langMenuLabel: 'Đổi ngôn ngữ',
      },
    },
  },
  themeConfig: {
    logo: '/logo-mark.svg',
    socialLinks: [{ icon: 'github', link: repo }],
    sidebar: {
      '/en/': sidebarEn,
      '/vi/': sidebar('vi'),
      // English-only pages keep the English navigation.
      '/adr/': sidebarEn,
      '/ROADMAP': sidebarEn,
    },
    outline: { level: [2, 3] },
    search: {
      provider: 'local',
      options: {
        locales: {
          vi: { translations: { button: { buttonText: 'Tìm kiếm', buttonAriaLabel: 'Tìm kiếm' },
            modal: { noResultsText: 'Không có kết quả cho', resetButtonTitle: 'Xóa', footer: { selectText: 'chọn', navigateText: 'di chuyển', closeText: 'đóng' } } } },
        },
      },
    },
    footer: { message: 'Apache-2.0', copyright: 'Bloomcast contributors' },
  },
})
