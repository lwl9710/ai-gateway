<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(
  defineProps<{
    data: number[]
    color?: string
    height?: number
  }>(),
  { color: '#46e0c0', height: 30 },
)

const W = 100
const H = computed(() => props.height)
const padT = 3
const padB = 3

const max = computed(() => Math.max(1, ...props.data))
const min = computed(() => Math.min(0, ...props.data))
const span = computed(() => Math.max(1, max.value - min.value))

const xFor = (i: number) =>
  props.data.length <= 1 ? W / 2 : (i * W) / (props.data.length - 1)
const yFor = (v: number) => padT + (H.value - padT - padB) * (1 - (v - min.value) / span.value)

const line = computed(() =>
  props.data
    .map((d, i) => `${i === 0 ? 'M' : 'L'} ${xFor(i).toFixed(1)} ${yFor(d).toFixed(1)}`)
    .join(' '),
)
const area = computed(() => {
  const base = H.value
  const first = xFor(0)
  const last = xFor(props.data.length - 1)
  return (
    `M ${first.toFixed(1)} ${base} ` +
    props.data.map((d, i) => `L ${xFor(i).toFixed(1)} ${yFor(d).toFixed(1)}`).join(' ') +
    ` L ${last.toFixed(1)} ${base} Z`
  )
})

const uid = 'sp' + Math.random().toString(36).slice(2, 8)
</script>

<template>
  <svg
    :viewBox="`0 0 ${W} ${H}`"
    width="100%"
    :height="H"
    preserveAspectRatio="none"
    class="spark"
  >
    <defs>
      <linearGradient :id="uid" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" :stop-color="color" stop-opacity="0.28" />
        <stop offset="100%" :stop-color="color" stop-opacity="0" />
      </linearGradient>
    </defs>
    <path :d="area" :fill="`url(#${uid})`" />
    <path
      :d="line"
      fill="none"
      :stroke="color"
      stroke-width="2"
      stroke-linejoin="round"
      stroke-linecap="round"
      vector-effect="non-scaling-stroke"
    />
  </svg>
</template>

<style scoped>
.spark {
  display: block;
}
</style>
