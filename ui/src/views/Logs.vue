<script setup lang="ts">
import { onMounted, computed } from 'vue'
import { NCard, NInput, NSelect, NSpace, NButton, NIcon, NEmpty, NTag, NPopconfirm, NPagination, useMessage } from 'naive-ui'
import { RefreshOutline, DocumentTextOutline } from '@vicons/ionicons5'
import { useLogsStore, useSettingsStore } from '../stores'
import { formatTime, formatMs, formatNumber, formatUsd } from '../utils/format'

const store = useLogsStore()
const settings = useSettingsStore()
const message = useMessage()
const retention = computed(() => settings.data?.log_retention_days ?? 0)

const protoOptions = [
  { label: 'OpenAI', value: 'openai' },
  { label: 'Anthropic', value: 'anthropic' },
]
const succOptions = [
  { label: '成功', value: 'yes' },
  { label: '失败', value: 'no' },
]
const successValue = computed(() => (store.success === true ? 'yes' : store.success === false ? 'no' : null))

let searchTimer: ReturnType<typeof setTimeout> | null = null
function onSearch(v: string) {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => store.setFilter({ search: v }), 350)
}
function onPageSize(s: number) {
  store.pageSize = s
  store.setPage(1)
}

onMounted(async () => {
  await Promise.all([store.load(), settings.load()])
})

async function clearAll() {
  await store.clearAll()
  message.success('已清空全部请求日志')
}
async function clearExpired() {
  const n = await store.clearExpired()
  message.success(n > 0 ? `已清理 ${n} 条过期日志` : '没有需要清理的过期日志')
}
const shortErr = (s: string) => (s.length > 56 ? s.slice(0, 56) + '…' : s)
async function copyErr(err: string) {
  if (!err) return
  try {
    await navigator.clipboard.writeText(err)
    message.success('错误信息已复制到剪贴板')
  } catch {
    message.error('复制失败')
  }
}
</script>

<template>
  <div class="page">
    <div class="toolbar">
      <NSpace align="center" :size="10" wrap>
        <NSelect :value="store.protocol" :options="protoOptions" placeholder="协议" clearable size="small" style="width:130px" @update:value="(v) => store.setFilter({ protocol: v })" />
        <NSelect :value="successValue" :options="succOptions" placeholder="结果" clearable size="small" style="width:110px" @update:value="(v) => store.setFilter({ success: v === 'yes' ? true : v === 'no' ? false : null })" />
        <NInput :value="store.search" placeholder="搜索 模型/供应商" clearable size="small" style="width:200px" @update:value="onSearch" />
      </NSpace>
      <NSpace :size="8" align="center">
        <NPopconfirm @positive-click="clearExpired">
          <template #trigger>
            <NButton size="small" :disabled="!retention">清理过期</NButton>
          </template>
          将删除 {{ retention }} 天前的请求日志，确定继续？
        </NPopconfirm>
        <NPopconfirm @positive-click="clearAll">
          <template #trigger>
            <NButton size="small" type="error" ghost>清空全部</NButton>
          </template>
          将删除所有请求日志，此操作不可恢复，确定继续？
        </NPopconfirm>
        <NButton size="small" @click="store.load()"><template #icon><NIcon :component="RefreshOutline" /></template>刷新</NButton>
      </NSpace>
    </div>

    <NCard :bordered="false">
      <NEmpty v-if="!store.list.length" description="暂无日志" />
      <div v-else class="tbl">
        <div class="th">
          <span>时间</span><span>供应商</span><span>模型</span><span>入口协议</span><span>状态</span><span>错误</span><span>延迟</span><span>Token</span><span>费用</span>
        </div>
        <div v-for="l in store.list" :key="l.id" class="tr">
          <span class="muted">{{ formatTime(l.ts) }}</span>
          <span class="prov">
            {{ l.provider_name || '-' }}
            <NTag v-if="l.provider_protocol" size="tiny" round :bordered="false" :type="l.provider_protocol === 'anthropic' ? 'info' : 'success'">
              {{ l.provider_protocol === 'anthropic' ? 'Anthropic' : 'OpenAI' }}
            </NTag>
          </span>
          <span class="muted">{{ l.model || '-' }}</span>
          <span>{{ l.protocol || '-' }}</span>
          <span :class="l.success ? 'ok' : 'err'">{{ l.status || '-' }}</span>
          <span
            class="err-cell"
            :class="{ copyable: !l.success && !!l.error }"
            :title="l.error ? l.error + '\n（点击复制完整错误）' : ''"
            @click="copyErr(l.error || '')"
          >{{ l.success || !l.error ? '' : shortErr(l.error) }}</span>
          <span class="muted">{{ formatMs(l.latency_ms) }}</span>
          <span class="muted">{{ formatNumber(l.prompt_tokens + l.completion_tokens) }}</span>
          <span>{{ formatUsd(l.cost_usd) }}</span>
        </div>
      </div>
      <NSpace justify="end" style="margin-top:12px">
        <NPagination
          :page="store.page"
          :page-size="store.pageSize"
          :item-count="store.total"
          :page-sizes="[20, 50, 100]"
          show-size-picker
          @update:page="store.setPage"
          @update:page-size="onPageSize"
        />
      </NSpace>
    </NCard>
    <div class="note"><NIcon :component="DocumentTextOutline" size="14" /><span>共 {{ store.total }} 条记录</span></div>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.toolbar { display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px; }
.tbl { font-size: 13px; }
.th, .tr { display: grid; grid-template-columns: 1.2fr 1fr 1.1fr 0.7fr 0.55fr 1.7fr 0.65fr 0.75fr 0.65fr; align-items: center; gap: 8px; padding: 9px 6px; }
.th { opacity: 0.5; font-size: 12px; border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.2)); }
.tr { border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.08)); }
.muted { opacity: 0.6; }
.prov { display: flex; align-items: center; gap: 6px; }
.ok { color: #73d13d; }
.err { color: #ff4d4f; }
.err-cell { color: #ff4d4f; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.err-cell.copyable { cursor: pointer; }
.err-cell.copyable:hover { opacity: 0.8; }
.note { margin-top: 10px; display: flex; align-items: center; gap: 6px; font-size: 12px; opacity: 0.5; }
</style>
