<script setup lang="ts">
import { computed } from 'vue'
import { NTag } from 'naive-ui'

const props = withDefaults(
  defineProps<{
    status: string
    domain: 'provider' | 'key' | 'request' | 'protocol'
    size?: 'small' | 'medium'
  }>(),
  { size: 'small' },
)

type TagType = 'success' | 'warning' | 'error' | 'info' | 'default'
type Entry = {
  label: string
  type?: TagType
  color?: { color: string; textColor: string } // 品牌色（协议）：color=底色，textColor=文字色
  dot?: boolean
}

const TABLE: Record<string, Record<string, Entry>> = {
  provider: {
    online: { label: '在线', type: 'success', dot: true },
    degraded: { label: '降级', type: 'warning', dot: true },
    offline: { label: '离线', type: 'default' },
  },
  key: {
    active: { label: '可用', type: 'success', dot: true },
    cooldown: { label: '冷却中', type: 'warning', dot: true },
    disabled: { label: '已禁用', type: 'default' },
  },
  request: {
    success: { label: '成功', type: 'success', dot: true },
    error: { label: '错误', type: 'error', dot: true },
    rate_limited: { label: '限流', type: 'warning', dot: true },
  },
  protocol: {
    openai: {
      label: 'OpenAI',
      color: { color: 'var(--brand-openai-bg)', textColor: 'var(--brand-openai)' },
      dot: true,
    },
    anthropic: {
      label: 'Anthropic',
      color: { color: 'var(--brand-anthropic-bg)', textColor: 'var(--brand-anthropic)' },
      dot: true,
    },
  },
}

const entry = computed<Entry>(
  () => TABLE[props.domain]?.[props.status] ?? { label: props.status, type: 'default' },
)
</script>

<template>
  <NTag
    :type="entry.type ?? 'default'"
    :color="entry.color"
    :size="size"
    round
    :bordered="false"
    class="pill"
  >
    <template v-if="entry.dot" #icon>
      <span class="dot" />
    </template>
    {{ entry.label }}
  </NTag>
</template>

<style scoped>
.pill {
  font-weight: 500;
  white-space: nowrap;
}
.dot {
  display: inline-block;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}
</style>
