<script setup lang="ts">
// Token 数值通用件：点击在 缩写/千分位精确值 间切换（主题色示意可点，hover 提亮 + 按压微缩）；
// 传入 detail 即启用悬浮明细 tooltip（缓存拆 写入/命中，色点与 --tok-* 同源）。
// 三处共用：总览 KPI 今日 Token 大数 / 请求日志 Token 列 / 网关密钥 Token 列。
import { ref } from 'vue'
import { NTooltip } from 'naive-ui'
import { formatNumber, formatNumberExact } from '../utils/format'

/** Token 构成明细（悬浮 tooltip 内容）；输入为未缓存 prompt 口径 */
interface TokDetail {
  input: number
  output: number
  cacheWrite: number
  cacheRead: number
}

withDefaults(
  defineProps<{
    /** 展示的合计值，缩写/精确值切换都基于它 */
    value: number
    /** 构成明细，传入即启用悬浮 tooltip */
    detail?: TokDetail
    /** tooltip 弹出方位（默认 top） */
    placement?: 'top' | 'bottom' | 'left' | 'right'
  }>(),
  { placement: 'top' },
)

// 切换态由组件实例自持：表格里逐行即逐实例，天然互不影响
const exact = ref(false)
</script>

<template>
  <!-- 外层兜底节点：tooltip 结构下也保证 attrs（如页面传入的 class）稳定落在根上 -->
  <span class="toknum">
    <NTooltip v-if="detail" :placement="placement">
      <template #trigger>
        <span class="tokv" title="点击切换：缩写 / 精确值" @click="exact = !exact">
          {{ exact ? formatNumberExact(value) : formatNumber(value) }}
        </span>
      </template>
      <div class="toknum-tip">
        <div class="pair"><i class="d-in" />输入 {{ formatNumberExact(detail.input) }}</div>
        <div class="pair"><i class="d-out" />输出 {{ formatNumberExact(detail.output) }}</div>
        <div class="pair"><i class="d-cache" />缓存写入 {{ formatNumberExact(detail.cacheWrite) }}</div>
        <div class="pair"><i class="d-cache" />缓存命中 {{ formatNumberExact(detail.cacheRead) }}</div>
        <div class="sum">合计 {{ formatNumberExact(value) }}</div>
      </div>
    </NTooltip>
    <span v-else class="tokv" title="点击切换：缩写 / 精确值" @click="exact = !exact">
      {{ exact ? formatNumberExact(value) : formatNumber(value) }}
    </span>
  </span>
</template>

<style scoped>
.toknum {
  display: inline-flex;
  align-items: baseline;
}
/* 可点数值：常显主题色（区别于 muted 数值、示意可点），hover 提亮 + 按压微缩；
   span 行内元素要 transform 需先 inline-block */
.tokv {
  display: inline-block;
  font-family: 'JetBrains Mono', Consolas, monospace;
  color: var(--accent);
  cursor: pointer;
  transition: color 0.15s ease, transform 0.1s ease;
}
.tokv:hover {
  color: var(--accent-hover);
}
.tokv:active {
  transform: scale(0.97);
}
</style>

<style>
/* 悬浮明细：NTooltip 悬浮层 teleport 到 body，scoped/:deep 选择器命中不了（祖先无本组件
   data-v 属性），必须走全局样式；类名 toknum-tip 为本组件专用，合计行加分隔强调 */
.toknum-tip {
  font-size: 11px;
  line-height: 1.7;
  text-align: left;
  font-family: 'JetBrains Mono', Consolas, monospace;
}
.toknum-tip .pair {
  display: flex;
  align-items: center;
  gap: 6px;
}
.toknum-tip .pair i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex: none;
}
.toknum-tip .d-in {
  background: var(--tok-in);
}
.toknum-tip .d-out {
  background: var(--tok-out);
}
.toknum-tip .d-cache {
  background: var(--tok-cache);
}
.toknum-tip .sum {
  margin-top: 3px;
  padding-top: 3px;
  border-top: 1px solid rgba(255, 255, 255, 0.16);
  font-weight: 600;
}
</style>
