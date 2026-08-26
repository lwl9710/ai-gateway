<script setup lang="ts">
import { computed } from 'vue'
import type { UsageTotals } from '../../api/types'
import KpiCard from '../KpiCard.vue'
import TokNum from '../TokNum.vue'
import SegmentedStat from '../ui/SegmentedStat.vue'

// Token 卡：TokNum 大数（点击切缩写/精确值 + 悬浮明细）
// + 输入/输出/缓存三段占比条。大数点击与悬浮行为由 TokNum 自带。
const props = withDefaults(
  defineProps<{
    totals: UsageTotals | null
    delta?: number | null // 环比昨日
    label?: string // 随筛选区间变化（今日 / 近 7 天 / 累计…）
  }>(),
  { label: '今日 Token' },
)

// 输入（未缓存 prompt）/ 输出 / 缓存（写入+命中）；占比只用于条形宽度，
// total=0 时全部归零避免除零
const brk = computed(() => {
  const tt = props.totals
  const input = tt?.prompt_tokens ?? 0
  const output = tt?.completion_tokens ?? 0
  const cache = (tt?.cache_creation_tokens ?? 0) + (tt?.cache_read_tokens ?? 0)
  const total = input + output + cache
  return {
    input,
    output,
    cache,
    total,
    inPct: total ? (input / total) * 100 : 0,
    outPct: total ? (output / total) * 100 : 0,
    cachePct: total ? (cache / total) * 100 : 0,
  }
})

const segments = computed(() => [
  { label: '输入', color: 'var(--tok-in)', value: brk.value.input, pct: brk.value.inPct },
  { label: '输出', color: 'var(--tok-out)', value: brk.value.output, pct: brk.value.outPct },
  { label: '缓存', color: 'var(--tok-cache)', value: brk.value.cache, pct: brk.value.cachePct },
])

// TokNum 悬浮明细（缓存拆 写入/命中）
const detail = computed(() => ({
  input: props.totals?.prompt_tokens ?? 0,
  output: props.totals?.completion_tokens ?? 0,
  cacheWrite: props.totals?.cache_creation_tokens ?? 0,
  cacheRead: props.totals?.cache_read_tokens ?? 0,
}))
</script>

<template>
  <KpiCard :delta="delta">
    <template #label>{{ label }}</template>
    <TokNum class="kpi-value" :value="totals?.tokens ?? 0" :detail="detail" placement="bottom" />
    <SegmentedStat :title="`${label} 构成：输入 / 输出 / 缓存`" :segments="segments" />
  </KpiCard>
</template>
