<script setup lang="ts">
// Branch diagrams drawn like Git Graph (and like the app's commit graph): one lane per
// line of development, each branch keeps its lane and color for its whole life, merges
// and forks are curves, and a branch's line converges into its parent commit.
//
// Usage in Markdown (commits newest first, parents by id):
//   <GitGraph :commits="[
//     { id: 'm', parents: ['c2', 'f1'], msg: 'Merge feature', refs: ['main'], head: true },
//     { id: 'f1', parents: ['c1'], msg: 'feat: panel', refs: ['feature'] },
//     { id: 'c2', parents: ['c1'], msg: 'fix: typo' },
//     { id: 'c1', parents: [], msg: 'initial', tags: ['v1.0'] },
//   ]" />
import { computed } from 'vue'

interface Commit {
  id: string
  parents: string[]
  msg?: string
  refs?: string[]
  remotes?: string[]
  tags?: string[]
  head?: boolean
  dim?: boolean
  mark?: string
}

const props = defineProps<{ commits: Commit[]; caption?: string }>()

// Palette of the app (git-graph PALETTE_LIGHT / PALETTE_DARK).
const LIGHT = ['#0969da', '#1a7f37', '#bc4c00', '#8250df', '#9a6700', '#0e7c86', '#cf222e', '#574ab8']
const DARK = ['#4fa3f7', '#3fb950', '#f0883e', '#d26ae0', '#e5c04b', '#2cc4c4', '#f76e8a', '#9e8cf7']

const ROW = 28
const LANE = 18
const PAD = 14
const R = 4.5

interface Seg { x1: number; y1: number; x2: number; y2: number; c: number }
interface Node { lane: number; c: number; merge: boolean; commit: Commit }

// Same rules as crates/git-graph: a node takes the leftmost lane waiting for it, the first
// parent continues straight down in that lane, other parents get a lane of their own.
const layout = computed(() => {
  const lanes: ({ want: string; c: number } | null)[] = []
  let next = 0
  const nodes: Node[] = []
  const segs: Seg[] = []
  const y = (i: number) => PAD + i * ROW
  const x = (l: number) => PAD + l * LANE
  const alloc = (want: string, c: number) => {
    const i = lanes.findIndex((s) => s === null)
    if (i >= 0) { lanes[i] = { want, c }; return i }
    lanes.push({ want, c }); return lanes.length - 1
  }
  let width = 1
  // Lanes a merge opened on the previous row: their line starts with the merge curve.
  let opened = new Set<number>()
  props.commits.forEach((cm, row) => {
    const waiting = lanes.map((s, i) => (s && s.want === cm.id ? i : -1)).filter((i) => i >= 0)
    let lane: number, c: number
    if (waiting.length) { lane = waiting[0]; c = lanes[lane]!.c } else { c = next++; lane = alloc(cm.id, c) }
    // Lines arriving from the row above.
    if (row > 0) {
      lanes.forEach((s, i) => {
        if (!s || opened.has(i)) return
        if (waiting.includes(i)) segs.push({ x1: x(i), y1: y(row - 1), x2: x(lane), y2: y(row), c: s.c })
        else if (i !== lane) segs.push({ x1: x(i), y1: y(row - 1), x2: x(i), y2: y(row), c: s.c })
      })
    }
    waiting.forEach((i) => (lanes[i] = null))
    const [first, ...rest] = cm.parents
    lanes[lane] = first !== undefined ? { want: first, c } : null
    const outs: { to: number; c: number }[] = []
    opened = new Set()
    for (const p of rest) {
      const e = lanes.findIndex((s) => s && s.want === p)
      if (e >= 0) outs.push({ to: e, c: lanes[e]!.c })
      else { const col = next++; const l = alloc(p, col); opened.add(l); outs.push({ to: l, c: col }) }
    }
    nodes.push({ lane, c, merge: cm.parents.length > 1, commit: cm })
    // Merge edges leave the node and reach the other lane on the next row.
    for (const o of outs) segs.push({ x1: x(lane), y1: y(row), x2: x(o.to), y2: y(row + 1), c: o.c })
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop()
    width = Math.max(width, lanes.length, lane + 1)
  })
  return { nodes, segs, width }
})

function path(s: Seg): string {
  if (s.x1 === s.x2) return `M${s.x1},${s.y1} L${s.x2},${s.y2}`
  const m = (s.y1 + s.y2) / 2
  return `M${s.x1},${s.y1} C${s.x1},${m} ${s.x2},${m} ${s.x2},${s.y2}`
}

const textX = computed(() => PAD + layout.value.width * LANE + 6)
const height = computed(() => PAD * 2 + (props.commits.length - 1) * ROW)

// Badges: approximate text width (monospace-ish estimate is enough for short names).
function badges(cm: Commit) {
  const out: { text: string; kind: string }[] = []
  for (const r of cm.refs ?? []) out.push({ text: r, kind: cm.head && r === cm.refs![0] ? 'head' : 'branch' })
  for (const r of cm.remotes ?? []) out.push({ text: r, kind: 'remote' })
  for (const t of cm.tags ?? []) out.push({ text: t, kind: 'tag' })
  return out
}
const bw = (t: string) => t.length * 6.6 + 12
function badgeLayout(cm: Commit) {
  let x = textX.value
  return badges(cm).map((b) => { const r = { ...b, x, w: bw(b.text) }; x += r.w + 5; return r })
}
function msgX(cm: Commit) {
  const b = badgeLayout(cm)
  return b.length ? b[b.length - 1].x + b[b.length - 1].w + 7 : textX.value
}
</script>

<template>
  <figure class="gitgraph">
    <svg :viewBox="`0 0 640 ${height}`" :height="height" width="100%" preserveAspectRatio="xMinYMin meet" role="img"
      :aria-label="caption ?? 'Branch diagram'">
      <g class="lines">
        <path v-for="(s, i) in layout.segs" :key="i" :d="path(s)" :class="`c${s.c % 8}`" />
      </g>
      <g v-for="(n, row) in layout.nodes" :key="n.commit.id" :class="{ dim: n.commit.dim }">
        <circle :cx="PAD + n.lane * LANE" :cy="PAD + row * ROW" :r="R"
          :class="[`c${n.c % 8}`, n.merge ? 'merge' : 'dot']" />
        <g v-for="b in badgeLayout(n.commit)" :key="b.text" :class="['badge', b.kind]">
          <rect :x="b.x" :y="PAD + row * ROW - 9" :width="b.w" height="18" rx="4" />
          <text :x="b.x + 6" :y="PAD + row * ROW + 4">{{ b.text }}</text>
        </g>
        <text class="msg" :x="msgX(n.commit)" :y="PAD + row * ROW + 4">{{ n.commit.msg ?? n.commit.id }}</text>
        <text v-if="n.commit.mark" class="mark" x="636" text-anchor="end" :y="PAD + row * ROW + 4">{{ n.commit.mark }}</text>
      </g>
    </svg>
    <figcaption v-if="caption">{{ caption }}</figcaption>
  </figure>
</template>

<style scoped>
.gitgraph { margin: 16px 0; padding: 8px 12px; border: 1px solid var(--vp-c-divider); border-radius: 8px; background: var(--vp-c-bg-soft); }
svg { display: block; max-width: 640px; font-family: var(--vp-font-family-base); font-size: 12.5px; }
.lines path { fill: none; stroke-width: 2; }
circle.dot { stroke: none; }
circle.merge { fill: var(--vp-c-bg-soft) !important; stroke-width: 2; }
.msg { fill: var(--vp-c-text-1); }
.mark { fill: var(--vp-c-text-2); font-family: var(--vp-font-family-mono); font-size: 11.5px; }
.dim { opacity: 0.35; }
.badge text { font-size: 11px; font-family: var(--vp-font-family-mono); }
.badge.head rect { fill: #1a7f37; } .badge.head text { fill: #fff; }
.badge.branch rect { fill: #ddf4ff; stroke: #54aeff; } .badge.branch text { fill: #0969da; }
.badge.remote rect { fill: none; stroke: var(--vp-c-text-3); } .badge.remote text { fill: var(--vp-c-text-2); }
.badge.tag rect { fill: #fff8c5; stroke: #d4a72c; } .badge.tag text { fill: #9a6700; }
figcaption { font-size: 13px; color: var(--vp-c-text-2); margin-top: 4px; }
</style>

<style>
/* Lane colors: the app's light palette, its dark palette in dark mode. */
.gitgraph .c0 { stroke: #0969da; fill: #0969da; } .gitgraph .c1 { stroke: #1a7f37; fill: #1a7f37; }
.gitgraph .c2 { stroke: #bc4c00; fill: #bc4c00; } .gitgraph .c3 { stroke: #8250df; fill: #8250df; }
.gitgraph .c4 { stroke: #9a6700; fill: #9a6700; } .gitgraph .c5 { stroke: #0e7c86; fill: #0e7c86; }
.gitgraph .c6 { stroke: #cf222e; fill: #cf222e; } .gitgraph .c7 { stroke: #574ab8; fill: #574ab8; }
.dark .gitgraph .c0 { stroke: #4fa3f7; fill: #4fa3f7; } .dark .gitgraph .c1 { stroke: #3fb950; fill: #3fb950; }
.dark .gitgraph .c2 { stroke: #f0883e; fill: #f0883e; } .dark .gitgraph .c3 { stroke: #d26ae0; fill: #d26ae0; }
.dark .gitgraph .c4 { stroke: #e5c04b; fill: #e5c04b; } .dark .gitgraph .c5 { stroke: #2cc4c4; fill: #2cc4c4; }
.dark .gitgraph .c6 { stroke: #f76e8a; fill: #f76e8a; } .dark .gitgraph .c7 { stroke: #9e8cf7; fill: #9e8cf7; }
.dark .gitgraph .badge.branch rect { fill: #0c2d6b; stroke: #388bfd; } .dark .gitgraph .badge.branch text { fill: #79c0ff; }
.dark .gitgraph .badge.tag rect { fill: #3b2e00; stroke: #9e6a03; } .dark .gitgraph .badge.tag text { fill: #e3b341; }
</style>
