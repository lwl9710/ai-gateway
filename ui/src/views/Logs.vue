<script setup lang="ts">
import { onMounted, onBeforeUnmount, computed, h, ref } from 'vue'
import {
  NInput, NSelect, NButton, NIcon, NPopconfirm, NPagination, NDataTable, NEmpty, NTag, useMessage,
  type DataTableColumns,
} from 'naive-ui'
import { RefreshOutline, TrashOutline, SearchOutline } from '@vicons/ionicons5'
import { useLogsStore, useSettingsStore } from '../stores'
import { isTauri } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatTime, formatMs, formatUsdAgg, tokOf } from '../utils/format'
import { protocolFilterOptions } from '../utils/platforms'
import PageHeader from '../components/PageHeader.vue'
import GlassCard from '../components/ui/GlassCard.vue'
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

const protoOptions = protocolFilterOptions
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

// Token 列：TokNum 组件渲染（点击切 缩写/精确值 + 悬浮明细 tooltip，缓存拆 写入/命中），
// 逐行即逐组件实例，切换态天然独立
function tokenCell(row: LogRow): ReturnType<typeof h> {
  const total = tokOf(row)
  // 合计 0（失败 / 中断 / 上游未回传 usage）：警示色 — 与普通空值的灰区分
  if (!total) {
    return h(
      'span',
      { class: 'tok-empty', title: '未回传 token 用量（失败 / 中断 / 上游未带 usage）' },
      '—',
    )
  }
  // 0 输出（有输入但上游未产出任何 completion token）：数值标警示色，其余行为不变
  return h(TokNum, {
    value: total,
    placement: 'left',
    class: row.completion_tokens === 0 ? 'tok-no-out' : undefined,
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
      // status=0：未拿到上游 HTTP 响应（请求超时 / 连接失败 / 网络错误 / 候选被跳过），具体原因见错误列
      const label = row.status ? String(row.status) : '失败'
      return h(NTag, { size: 'small', type: 'error', bordered: false }, { default: () => label })
    },
  },
  {
    title: '延迟',
    key: 'latency',
    width: 90,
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
    // 客户端请求的模型（路由别名）。定窄列：常见别名放下即可，超长省略+悬浮看全名
    title: '模型',
    key: 'model',
    width: 200,
    render: (row) => h('span', { class: 'muted clip', title: row.model }, row.model || '-'),
  },
  {
    // 别名经路由改写后实际发给上游的模型名；前置错误未达候选时为 '-'
    title: '上游模型',
    key: 'upstream_model',
    width: 200,
    render: (row) => h('span', { class: 'muted clip', title: row.upstream_model }, row.upstream_model || '-'),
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

// 搜索提交:350ms 尾随防抖;Enter / 点 X 清空跳过等待立即提交。
// 输入框必须用非受控(:default-value):IME 组词期间 naive-ui 不发 update:value,
// 防抖不会被组词重置,若受控绑定 store.search,上一次提交的 prop 回写会打断
// 进行中的拼音组词(每 350ms 断一次,体感即"输入卡/吞字");非受控下提交只读不写输入框
let searchTimer: ReturnType<typeof setTimeout> | null = null
let pendingSearch: string | null = null
const composing = ref(false)
function onSearch(v: string) {
  pendingSearch = v
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => commitSearch(pendingSearch ?? store.search), 350)
}
function commitSearch(v: string) {
  // 组词进行中不提交(此刻 v 只是组词前的旧文本,查询无意义还闪一次旧结果);
  // 组词结束 naive-ui 会补发 update:value,防抖自然重新计时
  if (composing.value) return
  if (searchTimer) {
    clearTimeout(searchTimer)
    searchTimer = null
  }
  pendingSearch = v
  // 与已提交值相同则不重查(未改动直接回车 / 防抖已触发过)
  if (v !== store.search) store.setFilter({ search: v })
}
function onSearchEnter(e: KeyboardEvent) {
  // IME 选词确认的 Enter 不触发提交
  if (e.isComposing) return
  commitSearch(pendingSearch ?? store.search)
}
// X 清空:naive-ui 先发 clear 事件再发 update:value(''),这里须立即提交空串,
// 不能依赖 pendingSearch(此刻它还是清空前(已提交)的旧值,会被防重守卫拦下)
function onClearSearch() {
  commitSearch('')
}
// 防抖窗口内切走路由时清掉挂起的触发，避免卸载后多打一次后台查询
onBeforeUnmount(() => {
  if (searchTimer) clearTimeout(searchTimer)
})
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
  <!-- 视口高度直接给定：topnav(52) + app 边框(2) + content 内边距(20×2) = 94；
       NScrollbar 内部高度链不可靠（.n-scrollbar-content 高度 auto），不能用 height:100% -->
  <div class="flex h-[calc(100vh-94px)] w-full flex-col">
    <PageHeader title="请求日志" description="每一次网关请求的记录（候选级失败逐条在列）">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览</NTag>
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

    <!-- 视口高度直接给定：topnav(52) + app 边框(2) + content 内边距(20×2) = 94
     （NScrollbar 内部高度链不可靠，不能用 height:100%） -->
    <GlassCard :fill="true" :body-flex="true">
      <!-- 筛选行：卡内表格上方，紧贴其所过滤的数据；
           small 控件高 28px，与页头 small 按钮同节奏 -->
      <div class="mb-3.5 flex flex-none flex-wrap items-center gap-2.5">
        <!-- 定宽套壳：原因见下（NSelect 同样写死 width:100%） -->
        <div class="w-[110px]">
          <NSelect
            :value="store.protocol"
            :options="protoOptions"
            placeholder="协议"
            clearable
            size="small"
            @update:value="(v) => store.setFilter({ protocol: v })"
          />
        </div>
        <div class="w-[96px]">
          <NSelect
            :value="successValue"
            :options="succOptions"
            placeholder="结果"
            clearable
            size="small"
            @update:value="(v) => store.setFilter({ success: v === 'yes' ? true : v === 'no' ? false : null })"
          />
        </div>
        <!-- 搜索为第三个筛选项：与前两项同组靠左；定宽套壳原因见上 -->
        <div class="w-[220px]">
          <NInput
            :default-value="store.search"
            placeholder="搜索 模型 / 供应商"
            clearable
            size="small"
            @update:value="onSearch"
            @clear="onClearSearch"
            @keydown.enter="onSearchEnter"
            @compositionstart="composing = true"
            @compositionend="composing = false"
          >
            <template #prefix>
              <NIcon :component="SearchOutline" class="text-faint" />
            </template>
          </NInput>
        </div>
      </div>

      <NDataTable
        class="min-h-0 flex-1"
        flex-height
        virtual-scroll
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

      <div class="flex flex-none items-center justify-end gap-3 border-t border-line pt-3.5">
        <span class="whitespace-nowrap text-xs text-faint">共 {{ store.total }} 条</span>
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
    </GlassCard>
  </div>
</template>

<style scoped>
/* 刷新按钮加载中：图标持续旋转（与总览 Go 用量卡 refbtn 同款动效）+ 禁用防重入；
   disabled 自带半透明会盖住动效，恢复全不透明（同 refbtn.spin 的处理） */
.spin {
  --n-opacity-disabled: 1;
}
.spin :deep(svg) {
  animation: refspin 0.9s linear infinite;
}
/* @keyframes refspin 在 global.css（与 UsageGauge 刷新按钮共用） */
/* 单元格内容由 NDataTable render 生成，需 :deep 穿透 scoped 边界 */
:deep(.muted) {
  color: var(--text-muted);
}
/* Token 空回：警示色标示（区别于普通空值的灰），双主题取 --warning */
:deep(.tok-empty) {
  color: var(--warning);
  font-family: 'JetBrains Mono', Consolas, monospace;
}
/* 0 输出的行：TokNum 数值整体改警示色（class 经 attrs 落在 TokNum 根节点上），
   hover 不回跳主题色 */
:deep(.tok-no-out .tokv),
:deep(.tok-no-out .tokv:hover) {
  color: var(--warning);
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

