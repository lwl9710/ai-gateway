<script setup lang="ts">
defineProps<{
  title: string
  description?: string
}>()
</script>

<template>
  <div class="page-head">
    <div class="titles">
      <h1 class="title">{{ title }}</h1>
      <p v-if="description" class="desc">{{ description }}</p>
    </div>
    <div class="actions">
      <slot name="actions" />
    </div>
  </div>
</template>

<style scoped>
.page-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 16px;
}
.titles {
  min-width: 0;
  /* 标题与描述同行（与总览页头一致），窄屏自动折行 */
  display: flex;
  align-items: baseline;
  gap: 12px;
  flex-wrap: wrap;
}
.title {
  margin: 0;
  font-size: 18px;
  font-weight: 650;
  letter-spacing: -0.01em;
  color: var(--text-strong);
}
.desc {
  margin: 0;
  font-size: 12px;
  color: var(--text-faint);
}
.actions {
  display: flex;
  align-items: center;
  gap: 8px;
  row-gap: 8px;
  flex-shrink: 0;
  /* 窄窗下控件组内换行而非溢出；换行后靠右对齐保持节奏 */
  flex-wrap: wrap;
  justify-content: flex-end;
}
</style>
