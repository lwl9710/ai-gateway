// ECharts 极薄 Vue 封装：init / setOption / ResizeObserver 自适应 / 卸载 dispose。
// option 为响应式时由父组件 computed 生成，主题切换 → option 变化 → 就地 setOption。
<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import echarts, { type ECharts, type EChartsCoreOption } from '../utils/echarts'

const props = defineProps<{ option: EChartsCoreOption }>()

const el = ref<HTMLDivElement | null>(null)
let chart: ECharts | null = null
let ro: ResizeObserver | null = null

onMounted(() => {
  if (!el.value) return
  chart = echarts.init(el.value)
  chart.setOption(props.option)
  // Tauri 窗口缩放 → 容器尺寸变化 → 图表重排
  ro = new ResizeObserver(() => chart?.resize())
  ro.observe(el.value)
})

watch(
  () => props.option,
  (o) => chart?.setOption(o, { notMerge: false }),
  { deep: true },
)

onBeforeUnmount(() => {
  ro?.disconnect()
  ro = null
  chart?.dispose()
  chart = null
})
</script>

<template>
  <div ref="el" class="echart" />
</template>

<style scoped>
.echart {
  width: 100%;
  height: 100%;
  min-height: 0;
}
</style>
