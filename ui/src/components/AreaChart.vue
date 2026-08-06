<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { formatNumber } from '../utils/format'

const props = withDefaults(
  defineProps<{
    data: { label: string; value: number }[]
    height?: number
    color?: string
    format?: (n: number) => string
  }>(),
  {
    height: 200,
    color: '#5b8def',
    format: formatNumber,
  },
)

const svgEl = ref<SVGSVGElement | null>(null)
const width = ref(640)
let ro: ResizeObserver | null = null

onMounted(() => {
  ro = new ResizeObserver((entries) => {
    const w = entries[0]?.contentRect.width
    if (w) width.value = w
  })
  if (svgEl.value) ro.observe(svgEl.value)
})
onBeforeUnmount(() => ro?.disconnect())

const W = computed(() => Math.max(220, width.value))
const H = computed(() => props.height)
const padL = 10
const padR = 10
const padT = 14
const padB = 26

const max = computed(() => Math.max(1, ...props.data.map((d) => d.value)))
const range = computed(() => max.value)

const xFor = (i: number) =>
  padL + (i * (W.value - padL - padR)) / Math.max(1, props.data.length - 1)
const yFor = (v: number) => padT + (H.value - padT - padB) * (1 - v / range.value)

const linePath = computed(() =>
  props.data
    .map((d, i) => `${i === 0 ? 'M' : 'L'} ${xFor(i).toFixed(1)} ${yFor(d.value).toFixed(1)}`)
    .join(' '),
)
const areaPath = computed(() => {
  const base = H.value - padB
  const first = xFor(0)
  const last = xFor(props.data.length - 1)
  return (
    `M ${first.toFixed(1)} ${base} ` +
    props.data.map((d, i) => `L ${xFor(i).toFixed(1)} ${yFor(d.value).toFixed(1)}`).join(' ') +
    ` L ${last.toFixed(1)} ${base} Z`
  )
})

const uid = Math.random().toString(36).slice(2, 8)
const skipLabels = computed(() => props.data.length > 16)
</script>

<template>
  <svg
    ref="svgEl"
    :viewBox="`0 0 ${W} ${H}`"
    width="100%"
    :height="H"
    preserveAspectRatio="none"
    class="area-chart"
  >
    <defs>
      <linearGradient :id="`grad-${uid}`" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" :stop-color="color" stop-opacity="0.35" />
        <stop offset="100%" :stop-color="color" stop-opacity="0.02" />
      </linearGradient>
    </defs>

    <path :d="areaPath" :fill="`url(#grad-${uid})`" />
    <path :d="linePath" fill="none" :stroke="color" stroke-width="2" stroke-linejoin="round" />

    <template v-for="(d, i) in data" :key="i">
      <circle :cx="xFor(i)" :cy="yFor(d.value)" r="2.5" :fill="color">
        <title>{{ d.label }}: {{ format(d.value) }}</title>
      </circle>
    </template>

    <g
      v-if="!skipLabels"
      class="x-labels"
      :style="{ fontSize: '11px' }"
    >
      <text
        v-for="(d, i) in data"
        :key="i"
        :x="xFor(i)"
        :y="H - 8"
        text-anchor="middle"
        fill="currentColor"
        opacity="0.5"
      >
        {{ d.label }}
      </text>
    </g>
  </svg>
</template>

<style scoped>
.area-chart {
  color: var(--n-text-color-3, #999);
  display: block;
}
</style>
