<script setup lang="ts">
import { onMounted, computed, h } from 'vue'
import {
  NInput, NSelect, NButton, NIcon, NPopconfirm, NPagination, NDataTable, NEmpty, NTag, useMessage,
  type DataTableColumns,
} from 'naive-ui'
import { RefreshOutline, TrashOutline } from '@vicons/ionicons5'
import { useLogsStore, useSettingsStore } from '../stores'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatTime, formatMs, formatNumber, formatUsd } from '../utils/format'
import PageHeader from '../components/PageHeader.vue'
import SectionCard from '../components/SectionCard.vue'
import StatusPill from '../components/StatusPill.vue'

const store = useLogsStore()
const settings = useSettingsStore()
const message = useMessage()
const { guard } = useGuardedAction()
const retention = computed(() => settings.data?.log_retention_days ?? 0)

const loadPage = guard(() => Promise.all([store.load(), settings.load()]), { error: '加载失败' })
onMounted(loadPage)

const protoOptions = [
  { label: 'OpenAI', value: 'openai' },
  { label: 'Anthropic', value: 'anthropic' },
]
const succOptions = [
  { label: '成功', value: 'yes' },
  { label: '失败', value: 'no' },
]
const successValue = computed(() => (store.success === true ? 'yes' : store.success === false ? 'no' : null))

const shortErr = (s: string) => (s.length > 56 ? s.slice(0, 56) + '…' : s)
async function copyErr(err: string | null) {
  if (!err) return
  try {
    await navigator.clipboard.writeText(err)
    message.success('错误信息已复制到剪贴板')
  } catch {
    message.error('复制失败')
  }
}

type LogRow = (typeof store.list)[number]
const columns: DataTableColumns<LogRow> = [
  {
    title: '时间',
    key: 'ts',
    render: (row) => h('span', { class: 'muted' }, formatTime(row.ts)),
  },
  {
    title: '供应商',
    key: 'provider',
    minWidth: 200,
    render: (row) =>
      h('span', { class: 'prov' }, [
        row.provider_name || '-',
        row.provider_protocol ? h(StatusPill, { status: row.provider_protocol, domain: 'protocol' }) : null,
      ]),
  },
  {
    title: '模型',
    key: 'model',
    render: (row) => h('span', { class: 'muted' }, row.model || '-'),
  },
  {
    title: '入口协议',
    key: 'protocol',
    width: 92,
    render: (row) => row.protocol || '-',
  },
  {
    title: '状态',
    key: 'status',
    width: 80,
    align: 'right',
    render: (row) => {
      if (row.success) return h(NTag, { size: 'small', type: 'success', bordered: false }, { default: () => String(row.status || 200) })
      // status=0：未收到上游响应（请求超时 / 连接失败 / 网络错误）
      const label = row.status ? String(row.status) : '超时'
      return h(NTag, { size: 'small', type: 'error', bordered: false }, { default: () => label })
    },
  },
  {
    title: '延迟',
    key: 'latency',
    align: 'right',
    render: (row) => h('span', { class: 'muted' }, formatMs(row.latency_ms)),
  },
  {
    title: 'Token',
    key: 'tokens',
    align: 'right',
    render: (row) => h('span', { class: 'muted' }, formatNumber(row.prompt_tokens + row.completion_tokens + (row.cache_creation_tokens ?? 0) + (row.cache_read_tokens ?? 0))),
  },
  {
    title: '费用',
    key: 'cost',
    align: 'right',
    render: (row) => formatUsd(row.cost_usd),
  },
  {
    title: '错误',
    key: 'error',
    render: (row) =>
      !row.success && row.error
        ? h(
            'span',
            {
              class: 'err-cell copyable',
              title: row.error + '\n（点击复制完整错误）',
              onClick: () => copyErr(row.error),
            },
            shortErr(row.error),
          )
        : h('span', { class: 'err-cell' }),
  },
]

let searchTimer: ReturnType<typeof setTimeout> | null = null
function onSearch(v: string) {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => store.setFilter({ search: v }), 350)
}
function onPageSize(s: number) {
  store.setPageSize(s)
}

const clearAll = guard(() => store.clearAll(), { success: '已清空全部请求日志', error: '清空失败' })
const clearExpired = guard(() => store.clearExpired(), {
  success: (n) => (n > 0 ? `已清理 ${n} 条过期日志` : '没有需要清理的过期日志'),
  error: '清理失败',
})
</script>

<template>
  <div class="page">
    <PageHeader title="请求日志" description="每一次网关请求的记录">
      <template #actions>
        <NPopconfirm @positive-click="clearExpired">
          <template #trigger>
            <NButton size="small" :disabled="!retention">
              <template #icon><NIcon :component="TrashOutline" /></template>清理过期
            </NButton>
          </template>
          将删除 {{ retention }} 天前的请求日志，确定继续？
        </NPopconfirm>
        <NPopconfirm @positive-click="clearAll">
          <template #trigger>
            <NButton size="small" type="error" ghost>
              <template #icon><NIcon :component="TrashOutline" /></template>清空全部
            </NButton>
          </template>
          将删除所有请求日志，此操作不可恢复，确定继续？
        </NPopconfirm>
        <NButton size="small" @click="store.load()">
          <template #icon><NIcon :component="RefreshOutline" /></template>刷新
        </NButton>
      </template>
    </PageHeader>

    <SectionCard :fill="true" :body-flex="true">
      <div class="filters">
        <NSelect
          :value="store.protocol"
          :options="protoOptions"
          placeholder="协议"
          clearable
          size="small"
          class="f-proto"
          @update:value="(v) => store.setFilter({ protocol: v })"
        />
        <NSelect
          :value="successValue"
          :options="succOptions"
          placeholder="结果"
          clearable
          size="small"
          class="f-succ"
          @update:value="(v) => store.setFilter({ success: v === 'yes' ? true : v === 'no' ? false : null })"
        />
        <NInput
          :value="store.search"
          placeholder="搜索 模型 / 供应商"
          clearable
          size="small"
          class="f-search"
          @update:value="onSearch"
        />
      </div>

      <NDataTable
        class="tbl"
        flex-height
        :loading="store.loading"
        :columns="columns"
        :data="store.list"
        :row-key="(row) => row.id"
        :row-class-name="(row) => (row.success ? '' : 'row-fail')"
      >
        <template #empty>
          <NEmpty description="暂无日志" />
        </template>
      </NDataTable>

      <div class="pager">
        <span class="total">共 {{ store.total }} 条</span>
        <NPagination
          :page="store.page"
          :page-size="store.pageSize"
          :item-count="store.total"
          :page-sizes="[20, 50, 100]"
          show-size-picker
          @update:page="store.setPage"
          @update:page-size="onPageSize"
        />
      </div>
    </SectionCard>
  </div>
</template>

<style scoped>
.page {
  width: 100%;
  /* NScrollbar 内部高度链不可靠（.n-scrollbar-content 高度 auto），这里用视口高度
     直接给定：header(44) + app 边框(2) + content 内边距(20×2) = 88 */
  height: calc(100vh - 88px);
  display: flex;
  flex-direction: column;
}
.filters {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 14px;
  flex: none;
}
.f-proto {
  width: 130px;
}
.f-succ {
  width: 110px;
}
.f-search {
  width: 220px;
}
.tbl {
  flex: 1 1 0%;
  min-height: 0;
}
.pager {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
  flex: none;
  padding-top: 14px;
  border-top: 1px solid var(--border-hairline);
}
.total {
  font-size: 12px;
  color: var(--text-faint);
  white-space: nowrap;
}
/* 单元格内容由 NDataTable render 生成，需 :deep 穿透 scoped 边界 */
:deep(.muted) {
  color: var(--text-muted);
}
:deep(.prov) {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
:deep(.ok) {
  color: var(--success);
  font-weight: 600;
}
:deep(.err) {
  color: var(--error);
  font-weight: 600;
}
:deep(.err-cell) {
  color: var(--error);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  display: inline-block;
  max-width: 100%;
}
:deep(.err-cell.copyable) {
  cursor: pointer;
}
:deep(.err-cell.copyable:hover) {
  opacity: 0.75;
}
/* 失败行整行淡红高亮（超时 / 非 2xx / 网络错误） */
:deep(.n-data-table-tr.row-fail > td) {
  background: color-mix(in srgb, var(--error) 7%, transparent);
}
</style>
