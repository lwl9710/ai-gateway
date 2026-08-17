<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { formatNumber } from '../utils/format'

const props = withDefaults(
  defineProps<{
    data: { label: string; value: number }[]
    height?: number
    color?: string
    format?: (n: number) => string
  }>(),
  {
    height: 200,
    color: '#46e0c0',
    format: formatNumber,
  },
)

const wrapEl = ref<HTMLDivElement | null>(null)
const svgEl = ref<SVGSVGElement | null>(null)
const width = ref(640)
let ro: ResizeObserver | null = null

onMounted(() => {
  ro = new ResizeObserver((entries) => {
    const w = entries[0]?.contentRect.width
    if (w) width.value = w
  })
  if (svgEl.value) ro.observe(svgEl.value)
})
onBeforeUnmount(() => ro?.disconnect())

const W = computed(() => Math.max(220, width.value))
const H = computed(() => props.height)
const padL = 10
const padR = 10
const padT = 12
const padB = 24

const max = computed(() => Math.max(1, ...props.data.map((d) => d.value)))
const range = computed(() => max.value)

const xFor = (i: number) =>
  padL + (i * (W.value - padL - padR)) / Math.max(1, props.data.length - 1)
const yFor = (v: number) => padT + (H.value - padT - padB) * (1 - v / range.value)

const linePath = computed(() =>
  props.data
    .map((d, i) => `${i === 0 ? 'M' : 'L'} ${xFor(i).toFixed(1)} ${yFor(d.value).toFixed(1)}`)
    .join(' '),
)
const areaPath = computed(() => {
  const base = H.value - padB
  const first = xFor(0)
  const last = xFor(props.data.length - 1)
  return (
    `M ${first.toFixed(1)} ${base} ` +
    props.data.map((d, i) => `L ${xFor(i).toFixed(1)} ${yFor(d.value).toFixed(1)}`).join(' ') +
    ` L ${last.toFixed(1)} ${base} Z`
  )
})

// 水平网格线（25/50/75%）
const gridLines = computed(() =>
  [0.25, 0.5, 0.75].map((f) => padT + (H.value - padT - padB) * (1 - f)),
)

const uid = Math.random().toString(36).slice(2, 8)
const skipLabels = computed(() => props.data.length > 16)

// ── 悬停交互 ──────────────────────────────────────────────
// 鼠标移动时吸附到最近数据点；viewBox 因 preserveAspectRatio="none" 不与像素 1:1，
// 必须用屏幕像素反算索引，再用 viewBox 单位画辅助线/高亮点，用像素定位浮层。
const hoverIndex = ref<number | null>(null)

// viewBox 坐标 → 容器像素坐标的换算。
// svg 横向拉伸填充容器（X 方向 viewBox 与像素不 1:1），需按宽度比例换算；
// 纵向高度固定 = H 像素（Y 方向 1:1），pxY 直接等于 viewBox 的 vy。
const vbToPxX = (vx: number) => (vx / W.value) * width.value

function onMove(e: MouseEvent) {
  const svg = svgEl.value
  if (!svg || props.data.length === 0) return
  const rect = svg.getBoundingClientRect()
  const px = e.clientX - rect.left
  // 像素 → 绘图区比例 → 最近索引（吸附，无需精准命中圆点）
  const plotW = width.value - padL - padR
  if (plotW <= 0) return
  const rel = (px - padL) / plotW
  const i = Math.round(rel * (props.data.length - 1))
  hoverIndex.value = Math.max(0, Math.min(props.data.length - 1, i))
}
function onLeave() {
  hoverIndex.value = null
}

// 当前悬停点（viewBox 坐标 + 像素坐标 + 数据），供模板渲染辅助线/高亮点/浮层。
const hover = computed(() => {
  const i = hoverIndex.value
  if (i === null) return null
  const d = props.data[i]
  if (!d) return null
  const vx = xFor(i)
  const vy = yFor(d.value)
  return {
    i,
    label: d.label,
    value: d.value,
    pxX: vbToPxX(vx),
    pxY: vy,
  }
})

// 浮层水平定位：默认放在吸附点上方居中，靠近左/右边界时翻转避免溢出容器。
const tipLeftPx = computed(() => {
  const h = hover.value
  if (!h) return 0
  const half = 60 // tip 预估半宽，仅用于边界翻转判定
  const minX = half + 6
  const maxX = width.value - half - 6
  return Math.max(minX, Math.min(maxX, h.pxX))
})
</script>

<template>
  <div ref="wrapEl" class="area-chart-wrap" @mousemove="onMove" @mouseleave="onLeave">
    <svg
      ref="svgEl"
      :viewBox="`0 0 ${W} ${H}`"
      width="100%"
      :height="H"
      preserveAspectRatio="none"
      class="area-chart"
    >
      <defs>
        <linearGradient :id="`grad-${uid}`" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" :stop-color="color" stop-opacity="0.24" />
          <stop offset="100%" :stop-color="color" stop-opacity="0.02" />
        </linearGradient>
      </defs>

      <g class="grid">
        <line
          v-for="(gy, i) in gridLines"
          :key="i"
          :x1="padL"
          :x2="W - padR"
          :y1="gy"
          :y2="gy"
          stroke="var(--border-hairline)"
          stroke-width="1"
          stroke-dasharray="3 4"
          vector-effect="non-scaling-stroke"
        />
      </g>

      <path :d="areaPath" :fill="`url(#grad-${uid})`" />
      <path
        :d="linePath"
        fill="none"
        :stroke="color"
        stroke-width="2"
        stroke-linejoin="round"
        stroke-linecap="round"
        vector-effect="non-scaling-stroke"
      />

      <!-- 悬停竖向辅助线 -->
      <line
        v-if="hover"
        :x1="xFor(hover.i)"
        :x2="xFor(hover.i)"
        :y1="padT"
        :y2="H - padB"
        :stroke="color"
        stroke-width="1"
        stroke-dasharray="3 3"
        stroke-opacity="0.5"
        vector-effect="non-scaling-stroke"
      />

      <!-- 数据点：悬停时高亮当前点，其余点淡化 -->
      <template v-for="(d, i) in data" :key="i">
        <circle
          v-if="hover?.i !== i"
          :cx="xFor(i)"
          :cy="yFor(d.value)"
          r="2.5"
          :fill="color"
          opacity="0.35"
        />
      </template>
      <circle
        v-if="hover"
        :cx="xFor(hover.i)"
        :cy="yFor(hover.value)"
        :r="4.5"
        :fill="color"
        :stroke="'var(--surface-elevated, #fff)'"
        stroke-width="2"
      />

      <g
        v-if="!skipLabels"
        class="x-labels"
        :style="{ fontSize: '11px' }"
      >
        <text
          v-for="(d, i) in data"
          :key="i"
          :x="xFor(i)"
          :y="H - 8"
          text-anchor="middle"
          fill="currentColor"
          opacity="0.5"
        >
          {{ d.label }}
        </text>
      </g>
    </svg>

    <!-- 自定义浮层 tooltip（贴合终端令牌） -->
    <div
      v-if="hover"
      class="area-tip"
      :style="{ left: tipLeftPx + 'px', top: Math.max(0, hover.pxY - 14) + 'px' }"
    >
      <span class="area-tip-label">{{ hover.label }}</span>
      <span class="area-tip-value" :style="{ color }">{{ format(hover.value) }}</span>
    </div>
  </div>
</template>

<style scoped>
.area-chart-wrap {
  position: relative;
  width: 100%;
}
.area-chart {
  color: var(--text-faint);
  display: block;
}
.area-tip {
  position: absolute;
  transform: translate(-50%, -100%);
  pointer-events: none;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  padding: 6px 9px;
  border-radius: var(--radius-control, 8px);
  background: var(--surface-elevated);
  color: var(--text-strong);
  border: 1px solid var(--border-hairline);
  box-shadow: var(--shadow-popover);
  white-space: nowrap;
  z-index: 5;
  font-size: 12px;
  line-height: 1.3;
}
.area-tip-label {
  color: var(--text-muted);
  font-size: 11px;
}
.area-tip-value {
  font-weight: 600;
  font-size: 13px;
}
</style>
