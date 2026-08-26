<script setup lang="ts">
// 供应商请求占比：ECharts 环形图，品牌色，中心显示总请求数（总览专用）。
import { computed } from 'vue'
import type { BreakdownRow } from '../../api'
import { useChartTheme } from '../../composables/useTheme'
import { formatNumber } from '../../utils/format'
import { brandColor } from '../../utils/brand'
import type { EChartsCoreOption } from '../../utils/echarts'
import EChart from '../EChart.vue'

const props = defineProps<{ rows: BreakdownRow[] }>()

const { palette } = useChartTheme()
const MONO_FONT = "'JetBrains Mono', Consolas, monospace"

const option = computed<EChartsCoreOption>(() => {
  const p = palette()
  const rows = props.rows.slice(0, 6)
  const total = rows.reduce((s, r) => s + r.requests, 0)
  return {
    animationDuration: 300,
    color: rows.map((r) => brandColor(r.label)),
    tooltip: {
      trigger: 'item',
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      formatter: (params: { name: string; value: number; percent: number }) =>
        `${params.name}<br/>${formatNumber(params.value)} 次 · ${params.percent}%`,
    },
    legend: {
      orient: 'vertical',
      right: 4,
      top: 'center',
      itemWidth: 8,
      itemHeight: 8,
      itemGap: 9,
      icon: 'circle',
      textStyle: { color: p.text2, fontSize: 11 },
      formatter: (name: string) => {
        const r = rows.find((x) => x.label === name)
        return r && total ? `${name}  ${Math.round((r.requests / total) * 100)}%` : name
      },
    },
    series: [
      {
        type: 'pie',
        radius: ['62%', '86%'],
        center: ['32%', '50%'],
        avoidLabelOverlap: true,
        itemStyle: { borderColor: p.surface, borderWidth: 2, borderRadius: 4 },
        label: {
          show: true,
          position: 'center',
          formatter: () => (total ? formatNumber(total) + '\n总请求' : '暂无\n数据'),
          color: p.text,
          fontSize: 15,
          fontWeight: 600,
          lineHeight: 20,
          fontFamily: MONO_FONT,
        },
        emphasis: { label: { show: false } },
        data: rows.map((r) => ({ name: r.label, value: r.requests })),
      },
    ],
  }
})
</script>

<template>
  <EChart :option="option" class="chart" />
</template>

<style scoped>
.chart {
  height: 216px;
}
</style>
