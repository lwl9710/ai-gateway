<script setup lang="ts">
// 按模型累计：ECharts 横向条形图，品牌色，条内标注请求数（总览专用）。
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
  return {
    animationDuration: 300,
    // 固定行高（34px/行）：模型数增减时条间距保持一致，不足整卡高度时底部自然留白
    grid: { left: 8, right: 60, top: 8, containLabel: true, height: rows.length * 34 },
    tooltip: {
      trigger: 'axis',
      // 条形较细（9px）：悬浮时不再画整行阴影带，tooltip 移到光标右上方，不压住条形
      axisPointer: { type: 'none' },
      position: (pt: number[]) => [pt[0] + 14, pt[1] - 32],
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      valueFormatter: (v: unknown) => formatNumber(Number(v)) + ' 次',
    },
    xAxis: { type: 'value', show: false },
    yAxis: {
      type: 'category',
      inverse: true,
      data: rows.map((r) => r.label),
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: { color: p.text2, fontSize: 10.5, fontFamily: MONO_FONT },
    },
    series: [
      {
        type: 'bar',
        barWidth: 16,
        itemStyle: { borderRadius: 8 },
        data: rows.map((r) => ({
          value: r.requests,
          itemStyle: { color: brandColor(r.label) },
        })),
        label: {
          show: true,
          position: 'insideRight',
          color: '#ffffff',
          fontSize: 10,
          fontFamily: MONO_FONT,
          formatter: (params: { value: number }) => formatNumber(params.value),
        },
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
