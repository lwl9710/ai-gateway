<script setup lang="ts">
import { onMounted, ref, computed } from 'vue'
import { NCard, NInput, NSelect, NSpace, NButton, NIcon, NEmpty, NTag } from 'naive-ui'
import { RefreshOutline, DocumentTextOutline } from '@vicons/ionicons5'
import { useLogsStore } from '../stores'
import { formatTime, formatMs, formatNumber, formatUsd } from '../utils/format'

const store = useLogsStore()
onMounted(() => store.load())

const fProto = ref<string | null>(null)
const fSuccess = ref<string | null>(null)
const fSearch = ref('')
const protoOptions = [
  { label: 'OpenAI', value: 'openai' },
  { label: 'Anthropic', value: 'anthropic' },
]
const succOptions = [
  { label: '成功', value: 'yes' },
  { label: '失败', value: 'no' },
]

const filtered = computed(() =>
  store.list.filter((l) => {
    if (fProto.value && l.protocol !== fProto.value) return false
    if (fSuccess.value === 'yes' && !l.success) return false
    if (fSuccess.value === 'no' && l.success) return false
    if (fSearch.value) {
      const q = fSearch.value.toLowerCase()
      if (!(l.model || '').toLowerCase().includes(q) && !(l.provider_name || '').toLowerCase().includes(q)) return false
    }
    return true
  }),
)
</script>

<template>
  <div class="page">
    <div class="toolbar">
      <NSpace align="center" :size="10" wrap>
        <NSelect v-model:value="fProto" :options="protoOptions" placeholder="协议" clearable size="small" style="width:130px" />
        <NSelect v-model:value="fSuccess" :options="succOptions" placeholder="结果" clearable size="small" style="width:110px" />
        <NInput v-model:value="fSearch" placeholder="搜索 模型/供应商" clearable size="small" style="width:200px" />
      </NSpace>
      <NButton size="small" @click="store.load()"><template #icon><NIcon :component="RefreshOutline" /></template>刷新</NButton>
    </div>

    <NCard :bordered="false">
      <NEmpty v-if="!filtered.length" description="暂无日志" />
      <div v-else class="tbl">
        <div class="th">
          <span>时间</span><span>供应商</span><span>模型</span><span>入口协议</span><span>状态</span><span>延迟</span><span>Token</span><span>费用</span>
        </div>
        <div v-for="l in filtered.slice(0, 100)" :key="l.id" class="tr">
          <span class="muted">{{ formatTime(l.ts) }}</span>
          <span class="prov">
            {{ l.provider_name || '-' }}
            <NTag v-if="l.provider_protocol" size="tiny" round :bordered="false" :type="l.provider_protocol === 'anthropic' ? 'info' : 'success'">
              {{ l.provider_protocol === 'anthropic' ? 'Anthropic' : 'OpenAI' }}
            </NTag>
          </span>
          <span class="muted">{{ l.model || '-' }}</span>
          <span>{{ l.protocol || '-' }}</span>
          <span :class="l.success ? 'ok' : 'err'">{{ l.success ? l.status : l.status }}</span>
          <span class="muted">{{ formatMs(l.latency_ms) }}</span>
          <span class="muted">{{ formatNumber(l.prompt_tokens + l.completion_tokens) }}</span>
          <span>{{ formatUsd(l.cost_usd) }}</span>
        </div>
      </div>
    </NCard>
    <div class="note"><NIcon :component="DocumentTextOutline" size="14" /><span>展示最近 200 条；日志取自用量记录表。</span></div>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.toolbar { display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px; }
.tbl { font-size: 13px; }
.th, .tr { display: grid; grid-template-columns: 1.3fr 1fr 1.2fr 0.8fr 0.6fr 0.7fr 0.8fr 0.7fr; align-items: center; gap: 8px; padding: 9px 6px; }
.th { opacity: 0.5; font-size: 12px; border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.2)); }
.tr { border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.08)); }
.muted { opacity: 0.6; }
.prov { display: flex; align-items: center; gap: 6px; }
.ok { color: #73d13d; }
.err { color: #ff4d4f; }
.note { margin-top: 10px; display: flex; align-items: center; gap: 6px; font-size: 12px; opacity: 0.5; }
</style>
