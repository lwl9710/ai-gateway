<script setup lang="ts">
// 7 日请求趋势：ECharts 折线面积图（总览专用，option 构建随组件收拢）。
import { computed } from 'vue'
import type { UsageDailyPoint } from '../../api'
import { useChartTheme } from '../../composables/useTheme'
import { formatNumber } from '../../utils/format'
import { graphic, type EChartsCoreOption } from '../../utils/echarts'
import EChart from '../EChart.vue'

const props = defineProps<{ days: UsageDailyPoint[] }>()

const { palette } = useChartTheme()
const MONO_FONT = "'JetBrains Mono', Consolas, monospace"

const option = computed<EChartsCoreOption>(() => {
  const p = palette()
  const days = props.days
  return {
    animationDuration: 300,
    grid: { left: 44, right: 16, top: 16, bottom: 26 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      axisPointer: { type: 'line', lineStyle: { color: p.axis } },
    },
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: days.map((d) => d.day),
      axisLine: { lineStyle: { color: p.axis } },
      axisTick: { show: false },
      axisLabel: { color: p.muted, fontSize: 10, fontFamily: MONO_FONT },
    },
    yAxis: {
      type: 'value',
      splitLine: { lineStyle: { color: p.split } },
      axisLabel: { color: p.muted, fontSize: 10, fontFamily: MONO_FONT, formatter: (v: number) => formatNumber(v) },
    },
    series: [
      {
        name: '请求',
        type: 'line',
        data: days.map((d) => d.requests),
        smooth: true,
        symbol: 'circle',
        symbolSize: 5,
        showSymbol: false,
        lineStyle: { width: 2.2, color: p.accent },
        itemStyle: { color: p.accent },
        areaStyle: {
          color: new graphic.LinearGradient(0, 0, 0, 1, [
            { offset: 0, color: p.areaFrom },
            { offset: 1, color: p.areaTo },
          ]),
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
