<script setup lang="ts">
// KPI 卡壳：标题行（label + 可选环比 delta）+ 内容插槽。
// .kc/.lb/.v 的排版样式集中在此，三张指标卡与 Go 用量卡共用同一视觉。
defineProps<{ delta?: number | null }>()

function fmtDelta(d: number | null): string {
  if (d == null) return ''
  return (d >= 0 ? '↑ ' : '↓ ') + Math.abs(d * 100).toFixed(1) + '%'
}
</script>

<template>
  <div class="kc">
    <div class="lb">
      <span><slot name="label" /></span>
      <slot name="extra" />
      <span v-if="delta != null" class="d" :class="delta >= 0 ? 'up' : 'dn'">{{ fmtDelta(delta) }}</span>
    </div>
    <slot />
  </div>
</template>

<style scoped>
.kc {
  background: var(--glass-bg);
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(1.4);
  backdrop-filter: blur(var(--glass-blur)) saturate(1.4);
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-card);
  box-shadow: var(--glass-highlight), var(--shadow-card);
  padding: 15px 17px 10px;
  overflow: hidden;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.kc .lb {
  font-size: 12px;
  color: var(--text-faint);
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}
.kc .d {
  font: 600 11px 'JetBrains Mono', Consolas, monospace;
}
.kc .d.up {
  color: var(--success);
}
.kc .d.dn {
  color: var(--error);
}
</style>
