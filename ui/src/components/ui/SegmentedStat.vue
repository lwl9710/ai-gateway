<script setup lang="ts">
import { computed } from 'vue'
import { formatNumber } from '../../utils/format'

// 分段占比读数：百分比行 + 占比条 + 图例行三件套自包含。
// 取代 Dashboard 内 tokpct/tokbar/tokleg 手写结构与父级 :deep() 穿透。
export interface SegStat {
  label: string
  color: string // CSS 颜色，建议引用令牌（如 var(--tok-in)）
  value: number // 绝对值（图例行展示）
  pct: number // 0~100，仅用于条形宽度
}

const props = defineProps<{
  segments: SegStat[]
  title?: string // 占比条悬浮提示
  empty?: string // 无数据时百分比行文案，默认 —
}>()

// total=0 时全部归零（除零保护由调用方负责），此处统一按无数据处理
const hasData = computed(() => props.segments.some((s) => s.pct > 0))
</script>

<template>
  <div class="ss">
    <div class="ss-row mono">
      <template v-if="hasData">
        <span v-for="s in segments" :key="`p-${s.label}`">
          <i class="dot" :style="{ background: s.color }" />{{ s.label }} {{ s.pct.toFixed(1) }}%
        </span>
      </template>
      <span v-else>{{ empty ?? '—' }}</span>
    </div>
    <div class="ss-bar" :title="title">
      <i
        v-for="s in segments"
        v-show="s.pct > 0"
        :key="`b-${s.label}`"
        :style="{ width: s.pct + '%', background: s.color }"
      />
    </div>
    <div class="ss-row mono">
      <template v-if="hasData">
        <span v-for="s in segments" :key="`l-${s.label}`">
          <i class="dot" :style="{ background: s.color }" />{{ s.label }} {{ formatNumber(s.value) }}
        </span>
      </template>
      <span v-else>暂无数据</span>
    </div>
  </div>
</template>

<style scoped>
.ss {
  display: flex;
  flex-direction: column;
  /* 撑满 KPI 卡剩余高度：让百分比行经 margin-top:auto 把整组钉到卡底，
     与订阅用量卡 UsageGauge 的 gbar 保持水平对齐 */
  flex: 1 1 0%;
}
.ss-row {
  display: flex;
  gap: 12px;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
}
.ss-row:first-child {
  /* 底部锚定：把 百分比+条+图例 整组压到卡底（配合父级 flex column） */
  margin-top: auto;
  padding-top: 8px;
}
.ss-row:last-child {
  /* 图例底距与原手写版一致，保证条形底边跨卡对齐 */
  margin-bottom: 2px;
}
.ss-row span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
}
.ss-bar {
  display: flex;
  gap: 2px;
  height: 10px; /* 与 UsageGauge gbar 同高 */
  border-radius: var(--radius-pill);
  background: var(--surface-2);
  overflow: hidden;
  margin: 6px 0 8px;
}
.ss-bar i {
  display: block;
  height: 100%;
  border-radius: 3px;
  min-width: 3px;
}
</style>
