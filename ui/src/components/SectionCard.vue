<script setup lang="ts">
import { computed, useSlots } from 'vue'
import { NCard } from 'naive-ui'

const props = withDefaults(
  defineProps<{
    title?: string
    description?: string
    interactive?: boolean
    padded?: boolean // 内容区内边距，默认 true
    fill?: boolean // 撑满父容器高度（同行卡片等高 / 表格占满剩余高度）
    bodyFlex?: boolean // 内容区纵向弹性布局（配合 fill：让内部组件如表格分配高度，此时内容区不自身滚动）
  }>(),
  { interactive: false, padded: true, fill: false, bodyFlex: false },
)

const slots = useSlots()
const hasHead = computed(() => !!(props.title || props.description || slots.actions))
// NCard 的 .n-card__content 默认已是 flex:1（naive cssr）；这里用 inline content-style
// 叠加 padding / 滚动 / 纵向弹性，优先级最高，避免依赖 :deep 穿透。
const contentStyle = computed(() => {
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
  <NCard
    class="section-card"
    :class="{ interactive, fill }"
    :bordered="true"
    :content-style="contentStyle"
  >
    <template v-if="title || description" #header>
      <div class="sc-titles">
        <div v-if="title" class="sc-title">{{ title }}</div>
        <div v-if="description" class="sc-desc">{{ description }}</div>
      </div>
    </template>
    <template v-if="$slots.actions" #header-extra>
      <div class="sc-actions"><slot name="actions" /></div>
    </template>
    <slot />
  </NCard>
</template>

<style scoped>
/* NCard 已提供背景 / 边框 / 圆角（经 App.vue 主题桥对齐 Infra Console），且根默认 flex column */
.section-card.interactive {
  cursor: pointer;
  transition: border-color 0.15s ease;
}
.section-card.interactive:hover {
  border-color: var(--border-strong);
}
/* 头部：内边距与底部发丝线 */
.section-card :deep(.n-card-header) {
  padding: 14px 18px 11px;
  border-bottom: 1px solid var(--border-hairline);
}
.section-card :deep(.n-card-header__main) {
  overflow: hidden;
}
/* 撑满父容器高度：grid 上下文用 height:100%（同行等高），flex column 上下文用 flex:1（表格占满剩余） */
.section-card.fill {
  height: 100%;
  flex: 1 1 0%;
  min-height: 0;
}
.section-card.fill :deep(.n-card-header) {
  flex: none;
}
.sc-titles {
  min-width: 0;
}
.sc-title {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-strong);
}
.sc-desc {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-muted);
}
.sc-actions {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
