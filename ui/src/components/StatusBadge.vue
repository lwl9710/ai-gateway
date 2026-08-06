<script setup lang="ts">
import { computed } from 'vue'
import { NTag } from 'naive-ui'

const props = defineProps<{
  status: string
  domain: 'provider' | 'key' | 'request' | 'protocol'
}>()

type Tone = 'default' | 'primary' | 'info' | 'success' | 'warning' | 'error'

const table: Record<string, Record<string, [Tone, string]>> = {
  provider: {
    online: ['success', '在线'],
    degraded: ['warning', '降级'],
    offline: ['default', '离线'],
  },
  key: {
    active: ['success', '可用'],
    cooldown: ['warning', '冷却中'],
    disabled: ['default', '已禁用'],
  },
  request: {
    success: ['success', '成功'],
    error: ['error', '错误'],
    rate_limited: ['warning', '限流'],
  },
  protocol: {
    openai: ['info', 'OpenAI'],
    anthropic: ['info', 'Anthropic'],
  },
}

const tone = computed<[Tone, string]>(() => {
  return table[props.domain]?.[props.status] ?? ['default', props.status]
})
</script>

<template>
  <NTag :type="tone[0]" size="small" :bordered="false" round>{{ tone[1] }}</NTag>
</template>
