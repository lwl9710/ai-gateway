<script setup lang="ts">
import { computed } from 'vue'

// 迷你走势线：手写 SVG path（KPI 卡内嵌场景，不值得上图表库）。
// viewBox 固定 100x24 配合 preserveAspectRatio=none 拉伸，
// vector-effect 保证描边不随拉伸变形。
const props = withDefaults(
  defineProps<{
    values: number[]
    stroke?: string // CSS 颜色，默认品牌强调色
  }>(),
  { stroke: 'var(--accent)' },
)

function sparkPath(vals: number[], w = 100, h = 24): string {
  if (vals.length < 2) return ''
  const max = Math.max(1, ...vals)
  return vals
    .map((v, i) => `${i === 0 ? 'M' : 'L'} ${((i * w) / (vals.length - 1)).toFixed(1)} ${(2 + (h - 5) * (1 - v / max)).toFixed(1)}`)
    .join(' ')
}

const d = computed(() => sparkPath(props.values))
</script>

<template>
  <svg v-if="d" class="sparkline" viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden="true">
    <path
      :d="d"
      fill="none"
      :stroke="stroke"
      stroke-width="1.8"
      vector-effect="non-scaling-stroke"
      stroke-linecap="round"
    />
  </svg>
</template>

<style scoped>
.sparkline {
  display: block;
  width: 100%;
  height: 26px;
}
</style>
