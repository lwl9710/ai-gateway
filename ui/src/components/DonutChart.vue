<script setup lang="ts">
import { computed } from 'vue'
import { formatNumber, formatPct } from '../utils/format'
import { brandColor } from '../utils/brand'

const props = withDefaults(
  defineProps<{
    data: { label: string; value: number; color?: string }[]
    size?: number
    thickness?: number
    centerLabel?: string
  }>(),
  { size: 168, thickness: 26 },
)

const total = computed(() => props.data.reduce((s, d) => s + d.value, 0) || 1)

function polar(cx: number, cy: number, r: number, deg: number) {
  const a = ((deg - 90) * Math.PI) / 180
  return { x: cx + r * Math.cos(a), y: cy + r * Math.sin(a) }
}
function arc(cx: number, cy: number, r: number, a0: number, a1: number) {
  const s = polar(cx, cy, r, a0)
  const e = polar(cx, cy, r, a1)
  const large = a1 - a0 > 180 ? 1 : 0
  return `M ${s.x.toFixed(2)} ${s.y.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${e.x.toFixed(2)} ${e.y.toFixed(2)}`
}

const cx = computed(() => props.size / 2)
const cy = computed(() => props.size / 2)
const r = computed(() => (props.size - props.thickness) / 2)

const segs = computed(() => {
  let acc = 0
  return props.data.map((d) => {
    const frac = d.value / total.value
    const a0 = acc * 360
    const a1 = (acc + frac) * 360
    acc += frac
    return {
      label: d.label,
      value: d.value,
      frac,
      // 默认色跟名称走（持久注册表），与扇区顺序无关
      color: d.color || brandColor(d.label),
      path: arc(cx.value, cy.value, r.value, a0, a1),
    }
  })
})
</script>

<template>
  <div class="donut">
    <svg :width="size" :height="size" :viewBox="`0 0 ${size} ${size}`">
      <circle
        :cx="cx"
        :cy="cy"
        :r="r"
        fill="none"
        stroke="currentColor"
        :stroke-width="thickness"
        opacity="0.08"
      />
      <path
        v-for="s in segs"
        :key="s.label"
        :d="s.path"
        fill="none"
        :stroke="s.color"
        :stroke-width="thickness"
        :stroke-linecap="data.length <= 2 ? 'round' : 'butt'"
      >
        <title>{{ s.label }}: {{ formatNumber(s.value) }} ({{ formatPct(s.frac) }})</title>
      </path>
      <text :x="cx" :y="cy - 2" text-anchor="middle" class="donut-total">
        {{ formatNumber(total) }}
      </text>
      <text :x="cx" :y="cy + 16" text-anchor="middle" class="donut-label">
        {{ centerLabel || '总计' }}
      </text>
    </svg>

    <div class="legend">
      <div v-for="s in segs" :key="s.label" class="legend-row">
        <span class="dot" :style="{ background: s.color }"></span>
        <span class="name">{{ s.label }}</span>
        <span class="pct">{{ formatPct(s.frac) }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.donut {
  display: flex;
  align-items: center;
  gap: 20px;
  color: var(--n-text-color, #333);
}
.donut-total {
  font-size: 18px;
  font-weight: 700;
  fill: currentColor;
}
.donut-label {
  font-size: 11px;
  opacity: 0.5;
  fill: currentColor;
}
.legend {
  flex: 1;
  min-width: 0;
}
.legend-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 0;
  font-size: 12.5px;
}
.dot {
  width: 9px;
  height: 9px;
  border-radius: 2px;
  flex-shrink: 0;
}
.name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pct {
  opacity: 0.6;
  font-variant-numeric: tabular-nums;
}
</style>
