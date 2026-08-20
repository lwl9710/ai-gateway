<script setup lang="ts">
import { onMounted, computed, h, ref } from 'vue'
import {
  NInput, NSelect, NButton, NIcon, NPopconfirm, NPagination, NDataTable, NEmpty, NTag, useMessage,
  type DataTableColumns,
} from 'naive-ui'
import { RefreshOutline, TrashOutline } from '@vicons/ionicons5'
import { useLogsStore, useSettingsStore } from '../stores'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatTime, formatMs, formatUsdAgg } from '../utils/format'
import PageHeader from '../components/PageHeader.vue'
import SectionCard from '../components/SectionCard.vue'
import StatusPill from '../components/StatusPill.vue'
import TokNum from '../components/TokNum.vue'

const store = useLogsStore()
const settings = useSettingsStore()
const message = useMessage()
const { guard } = useGuardedAction()
const retention = computed(() => settings.data?.log_retention_days ?? 0)

const loadPage = guard(() => Promise.all([store.load(), settings.load()]), { error: '加载失败' })
onMounted(loadPage)

// 手动刷新：本地日志接口几十毫秒即返回，loading 一闪而过旋转动画根本看不见；
// 与 500ms 最短展示时长并跑，保证动画可感知（guard 顺带防重入）
const refreshing = ref(false)
const refresh = guard(
  () => Promise.all([store.load(), new Promise((r) => setTimeout(r, 500))]),
  { busy: refreshing, error: '刷新失败' },
)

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

// 单行合计（输入+输出+缓存写入+命中），供 Token 列渲染
function tokOf(l: { prompt_tokens: number; completion_tokens: number; cache_creation_tokens?: number; cache_read_tokens?: number }): number {
  return l.prompt_tokens + l.completion_tokens + (l.cache_creation_tokens ?? 0) + (l.cache_read_tokens ?? 0)
}

// Token 列：TokNum 组件渲染（点击切 缩写/精确值 + 悬浮明细 tooltip，缓存拆 写入/命中），
// 逐行即逐组件实例，切换态天然独立
function tokenCell(row: LogRow): ReturnType<typeof h> {
  const total = tokOf(row)
  if (!total) return h('span', { class: 'muted' }, '—')
  return h(TokNum, {
    value: total,
    placement: 'left',
    detail: {
      input: row.prompt_tokens,
      output: row.completion_tokens,
      cacheWrite: row.cache_creation_tokens ?? 0,
      cacheRead: row.cache_read_tokens ?? 0,
    },
  })
}

const columns: DataTableColumns<LogRow> = [
  {
    title: '时间',
    key: 'ts',
    width: 180,
    render: (row) => h('span', { class: 'muted' }, formatTime(row.ts)),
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
    width: 76,
    align: 'right',
    render: (row) => h('span', { class: 'muted' }, formatMs(row.latency_ms)),
  },
  {
    title: 'Token',
    key: 'tokens',
    align: 'right',
    width: 120,
    render: (row) => tokenCell(row),
  },
  {
    title: '费用',
    key: 'cost',
    width: 78,
    align: 'right',
    // 单条日志费用恒定百分位（两位小数），与聚合口径 formatUsdAgg 一致
    render: (row) => formatUsdAgg(row.cost_usd),
  },
  {
    // 定窄列：常见模型名（gpt-4o-mini / claude-sonnet-4 级别）放下即可，超长省略+悬浮看全名
    title: '模型',
    key: 'model',
    width: 200,
    render: (row) => h('span', { class: 'muted clip', title: row.model }, row.model || '-'),
  },
  {
    // 定窄列：名称省略截断，协议 pill 不参与压缩；剩余宽度全部让给错误列
    title: '供应商',
    key: 'provider',
    width: 230,
    render: (row) =>
      h('span', { class: 'prov' }, [
        h('span', { class: 'prov-name', title: row.provider_name }, row.provider_name || '-'),
        row.provider_protocol ? h(StatusPill, { status: row.provider_protocol, domain: 'protocol' }) : null,
      ]),
  },
  {
    title: '错误',
    key: 'error',
    minWidth: 200,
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
        <NButton size="small" :class="{ spin: refreshing }" :disabled="refreshing" @click="refresh">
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
        :loading="store.loading || refreshing"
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
/* 刷新按钮加载中：图标持续旋转（与总览 Go 用量卡 refbtn 同款动效）+ 禁用防重入；
   disabled 自带半透明会盖住动效，恢复全不透明（同 refbtn.spin 的处理） */
.spin {
  --n-opacity-disabled: 1;
}
.spin :deep(svg) {
  animation: refspin 0.9s linear infinite;
}
@keyframes refspin {
  to {
    transform: rotate(360deg);
  }
}
/* 单元格内容由 NDataTable render 生成，需 :deep 穿透 scoped 边界 */
:deep(.muted) {
  color: var(--text-muted);
}
:deep(.prov) {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
}
/* 名称 min-width:0 允许 flex 子项收缩到内容宽以下再省略；pill flex:none 恒保形 */
:deep(.prov-name) {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
:deep(.prov .pill) {
  flex: none;
}
:deep(.clip) {
  display: inline-block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  vertical-align: bottom;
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

