<script setup lang="ts">
import { computed } from 'vue'
import { formatNumber } from '../utils/format'

const props = withDefaults(
  defineProps<{
    items: { label: string; value: number; color?: string; sub?: string }[]
    format?: (n: number) => string
  }>(),
  { format: formatNumber },
)

const palette = ['#5b8def', '#36cfc9', '#9254de', '#ff7a45', '#ffc53d', '#73d13d', '#ff4d4f']
const max = computed(() => Math.max(1, ...props.items.map((i) => i.value)))
</script>

<template>
  <div class="barlist">
    <div v-for="(it, i) in items" :key="it.label" class="row">
      <div class="meta">
        <span class="label">{{ it.label }}</span>
        <span v-if="it.sub" class="sub">{{ it.sub }}</span>
      </div>
      <div class="track">
        <div
          class="fill"
          :style="{
            width: (it.value / max) * 100 + '%',
            background: it.color || palette[i % palette.length],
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
}
.meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.label {
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sub {
  font-size: 11px;
  opacity: 0.5;
}
.track {
  height: 8px;
  background: var(--surface-2);
  border-radius: 4px;
  overflow: hidden;
}
.fill {
  height: 100%;
  border-radius: 4px;
  transition: width 0.4s ease;
}
.val {
  text-align: right;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  opacity: 0.85;
}
</style>
