<script setup lang="ts">
import { computed } from 'vue'
import KpiCard from '../KpiCard.vue'
import SegmentedStat from '../ui/SegmentedStat.vue'

// 成功率卡：成功 / 失败两段占比条，数据与总请求数同口径。
const props = withDefaults(
  defineProps<{
    /** 区间内总请求；null = 无数据 */
    total: number | null
    successCount: number | null
    /** 区间文案（今日 / 近 7 天 / 累计…），用于占比条悬浮标题 */
    rangeLabel?: string
  }>(),
  { rangeLabel: '今日' },
)

const brk = computed(() => {
  const total = props.total ?? 0
  const ok = props.successCount ?? 0
  const fail = Math.max(0, total - ok)
  return {
    total,
    fail,
    okPct: total ? (ok / total) * 100 : 0,
    failPct: total ? (fail / total) * 100 : 0,
  }
})

const segments = computed(() => [
  { label: '成功', color: 'var(--success)', value: props.successCount ?? 0, pct: brk.value.okPct },
  { label: '失败', color: 'var(--error)', value: brk.value.fail, pct: brk.value.failPct },
])
</script>

<template>
  <KpiCard>
    <template #label>成功率</template>
    <div class="kpi-value">
      {{ brk.total ? (((props.successCount ?? 0) / brk.total) * 100).toFixed(1) + '%' : '—' }}
    </div>
    <SegmentedStat :title="`${rangeLabel}请求构成：成功 / 失败`" :segments="segments" />
  </KpiCard>
</template>
