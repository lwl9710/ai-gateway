<script setup lang="ts">
import { computed, type Component } from 'vue'
import { NIcon } from 'naive-ui'
import { formatDelta } from '../utils/format'

const props = withDefaults(
  defineProps<{
    label: string
    value: string | number
    icon?: Component
    tone?: 'accent' | 'teal' | 'orange' | 'green' | 'violet'
    delta?: number | null
  }>(),
  { tone: 'accent', delta: null },
)

// 终端磷光色板（与 global.css 语义色同族，深底可读）
const TONES: Record<string, { c: string; bg: string }> = {
  accent: { c: '#46e0c0', bg: 'rgba(70, 224, 192, 0.12)' },
  teal: { c: '#4fd6e0', bg: 'rgba(79, 214, 224, 0.12)' },
  orange: { c: '#f0b429', bg: 'rgba(240, 180, 41, 0.12)' },
  green: { c: '#3ddc84', bg: 'rgba(61, 220, 132, 0.12)' },
  violet: { c: '#b18cff', bg: 'rgba(177, 140, 255, 0.14)' },
}

const chip = computed(() => TONES[props.tone] ?? TONES.accent)
const hasDelta = computed(() => props.delta != null && !Number.isNaN(props.delta))
const deltaUp = computed(() => (props.delta ?? 0) >= 0)
</script>

<template>
  <section class="stat-card">
    <div class="top">
      <span class="label">{{ label }}</span>
      <span v-if="icon" class="chip" :style="{ background: chip.bg, color: chip.c }">
        <NIcon :component="icon" :size="16" />
      </span>
    </div>
    <div class="value tnum">{{ value }}</div>
    <div class="foot">
      <span
        v-if="hasDelta"
        class="delta"
        :class="deltaUp ? 'up' : 'down'"
      >{{ formatDelta(delta!) }}</span>
      <span v-else class="delta-placeholder" />
      <div v-if="$slots.sparkline" class="spark-wrap">
        <slot name="sparkline" />
      </div>
    </div>
  </section>
</template>

<style scoped>
.stat-card {
  background: var(--surface-elevated);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-card);
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  /* KPI 网格同行等高：撑满 NGridItem，避免与同行自定义卡片(如 Go 用量卡)高度不齐 */
  height: 100%;
  box-sizing: border-box;
}
.top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.label {
  font-size: 12.5px;
  color: var(--text-muted);
}
.chip {
  width: 30px;
  height: 30px;
  border-radius: var(--radius-control);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.value {
  font-family: 'JetBrains Mono', 'Fira Code', 'SF Mono', Consolas, monospace;
  font-size: 26px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--text-strong);
  line-height: 1.1;
  font-variant-numeric: tabular-nums;
}
.foot {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 8px;
  min-height: 22px;
}
.delta {
  font-size: 12px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  padding: 2px 7px;
  border-radius: var(--radius-pill);
}
.delta.up {
  color: var(--success);
  background: var(--success-tint);
}
.delta.down {
  color: var(--error);
  background: var(--error-tint);
}
.delta-placeholder {
  width: 1px;
}
.spark-wrap {
  width: 92px;
  flex-shrink: 0;
}
</style>
