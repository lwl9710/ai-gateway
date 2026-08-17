<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(
  defineProps<{
    active: number
    cooldown: number
    disabled: number
    height?: number
  }>(),
  { height: 7 },
)

const total = computed(() => props.active + props.cooldown + props.disabled)
const pct = (n: number) => (total.value > 0 ? (n / total.value) * 100 : 0)
</script>

<template>
  <div class="kpb-track" :style="{ height: height + 'px' }">
    <div v-if="active" class="seg s-active" :style="{ width: pct(active) + '%' }" />
    <div v-if="cooldown" class="seg s-cooldown" :style="{ width: pct(cooldown) + '%' }" />
    <div v-if="disabled" class="seg s-disabled" :style="{ width: pct(disabled) + '%' }" />
    <span v-if="!total" class="kpb-empty">未设置密钥</span>
  </div>
</template>

<style scoped>
.kpb-track {
  display: flex;
  border-radius: 999px;
  overflow: hidden;
  background: var(--surface-2);
  align-items: center;
  justify-content: center;
  min-height: 14px; /* 统一高度：有/无密钥一致、无跳变（再细则放不下「未设置密钥」文字） */
}
.seg {
  height: 100%;
  min-width: 3px;
}
.s-active {
  background: var(--success);
}
.s-cooldown {
  background: var(--warning);
}
.s-disabled {
  background: var(--text-faint);
  opacity: 0.6;
}
.kpb-empty {
  font-size: 11px;
  line-height: 1;
  color: var(--text-faint);
}
</style>
