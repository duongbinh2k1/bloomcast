import { h } from 'vue'
import DefaultTheme from 'vitepress/theme'
import HeroFlow from './HeroFlow.vue'
import Playground from './demo/Playground.vue'
import './brand.css'

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, { 'home-hero-image': () => h(HeroFlow) }),
  enhanceApp({ app }) {
    app.component('Playground', Playground)
  },
}
