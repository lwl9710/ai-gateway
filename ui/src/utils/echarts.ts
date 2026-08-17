// ECharts 按需注册：只打包用到的图表 / 组件 / 渲染器（桌面端本地资源，但仍控制体积）。
// 全站统一从这里 import，禁止直接引 'echarts' 全量包。
import * as echarts from 'echarts/core'
import { LineChart, BarChart, PieChart } from 'echarts/charts'
import {
  GridComponent,
  TooltipComponent,
  LegendComponent,
  DataZoomComponent,
} from 'echarts/components'
import { CanvasRenderer } from 'echarts/renderers'

echarts.use([
  LineChart,
  BarChart,
  PieChart,
  GridComponent,
  TooltipComponent,
  LegendComponent,
  DataZoomComponent,
  CanvasRenderer,
])

export default echarts
export { graphic } from 'echarts/core'
export type { EChartsCoreOption } from 'echarts/core'
export type { ECharts } from 'echarts/core'
