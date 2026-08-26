<script setup lang="ts">
import { computed, useSlots } from 'vue'

// 玻璃卡片：自研基础件（P1 起新页面使用），替代 SectionCard(NCard)。
// 公开 API 与 SectionCard 对齐，存量页在 P2 逐页替换时改一行 import 即可。
// 玻璃表面规则见 global.css「性能守则」：仅顶层表面，弹层禁用。
const props = withDefaults(
  defineProps<{
    title?: string
    description?: string
    interactive?: boolean
    padded?: boolean // 内容区内边距，默认 true
    fill?: boolean // 撑满父容器高度（grid 同行等高 / flex 表格占满剩余）
    bodyFlex?: boolean // 内容区纵向弹性布局（配合 fill，此时内容区不自身滚动）
  }>(),
  { interactive: false, padded: true, fill: false, bodyFlex: false },
)

const slots = useSlots()
const hasHead = computed(() => !!(props.title || props.description || slots.actions))
const bodyStyle = computed(() => {
  let s = props.padded ? 'padding: 15px 18px;' : 'padding: 0;'
  if (props.fill) {
    s += 'flex: 1 1 0%; min-height: 0;'
    s += props.bodyFlex
      ? 'display: flex; flex-direction: column; overflow: hidden;'
      : 'overflow-y: auto;'
  }
  return s
})
</script>

<template>
  <section class="gc" :class="{ interactive, fill }">
    <header v-if="hasHead" class="gc-head">
      <div class="gc-titles">
        <div v-if="title" class="gc-title">{{ title }}</div>
        <div v-if="description" class="gc-desc">{{ description }}</div>
      </div>
      <div v-if="slots.actions" class="gc-actions"><slot name="actions" /></div>
    </header>
    <div class="gc-body" :style="bodyStyle"><slot /></div>
  </section>
</template>

<style scoped>
.gc {
  display: flex;
  flex-direction: column;
  min-width: 0;
  background: var(--glass-bg);
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(1.4);
  backdrop-filter: blur(var(--glass-blur)) saturate(1.4);
  border: 1px solid var(--glass-border);
  border-radius: var(--radius-card);
  box-shadow: var(--glass-highlight), var(--shadow-card);
}
.gc.interactive {
  cursor: pointer;
  transition: border-color 0.15s ease;
}
.gc.interactive:hover {
  border-color: var(--border-strong);
}
/* 撑满父容器高度：grid 上下文用 height:100%（同行等高），flex column 上下文用 flex:1 */
.gc.fill {
  height: 100%;
  flex: 1 1 0%;
  min-height: 0;
}
.gc.fill .gc-head {
  flex: none;
}
.gc-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 18px 11px;
  border-bottom: 1px solid var(--border-hairline);
}
.gc-titles {
  min-width: 0;
}
.gc-title {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-strong);
}
.gc-desc {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-muted);
}
.gc-actions {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
