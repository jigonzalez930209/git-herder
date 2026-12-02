import DefaultTheme from 'vitepress/theme'
import type { Theme } from 'vitepress'
import GitGraph from './GitGraph.vue'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    app.component('GitGraph', GitGraph)
  },
} satisfies Theme
