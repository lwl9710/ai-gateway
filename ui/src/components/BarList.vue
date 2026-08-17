<script setup lang="ts">
import { computed } from 'vue'
import { formatNumber } from '../utils/format'
import { brandColor } from '../utils/brand'

const props = withDefaults(
  defineProps<{
    items: { label: string; value: number; color?: string; sub?: string }[]
    format?: (n: number) => string
  }>(),
  { format: formatNumber },
)

const max = computed(() => Math.max(1, ...props.items.map((i) => i.value)))
</script>

<template>
  <div class="barlist">
    <div v-for="it in items" :key="it.label" class="row">
      <div class="meta">
        <span class="label">{{ it.label }}</span>
        <span v-if="it.sub" class="sub">{{ it.sub }}</span>
      </div>
      <div class="track">
        <div
          class="fill"
          :style="{
            width: (it.value / max) * 100 + '%',
            // 默认色跟名称走（持久注册表），跟排序位置无关——排名变化不会换色
            background: it.color || brandColor(it.label),
          }"
        ></div>
      </div>
      <div class="val">{{ format(it.value) }}</div>
    </div>
  </div>
</template>

<style scoped>
.barlist {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.row {
  display: grid;
  grid-template-columns: 150px 1fr 70px;
  align-items: center;
  gap: 12px;
  padding: 3px 4px;
  margin: 0 -4px;
  border-radius: 3px;
  transition: background 0.12s ease;
}
.row:hover {
  background: var(--surface-1);
}
.meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.label {
  font-size: 13px;
  color: var(--text-default);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: color 0.12s ease;
}
.row:hover .label {
  color: var(--text-strong);
}
.sub {
  font-size: 11px;
  color: var(--text-faint);
}
.track {
  height: 14px;
  background: var(--surface-2);
  border-radius: 2px;
  overflow: hidden;
}
.fill {
  height: 100%;
  border-radius: 2px;
  transition: width 0.5s cubic-bezier(0.22, 1, 0.36, 1);
}
.val {
  text-align: right;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  color: var(--text-muted);
  transition: color 0.12s ease;
}
.row:hover .val {
  color: var(--text-strong);
}
</style>
