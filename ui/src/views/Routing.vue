<script setup lang="ts">
import { onMounted, computed, reactive, ref } from 'vue'
import {
  NIcon, NTag, NButton, NInput, NSelect, NInputNumber,
  NSwitch, NFormItem, NPopconfirm, NEmpty, useMessage,
} from 'naive-ui'
import { AddOutline, ArrowForwardOutline, CloudDownloadOutline, CreateOutline, TrashOutline, AddCircleOutline, RemoveCircleOutline } from '@vicons/ionicons5'
import { useRoutingStore, useProvidersStore } from '../stores'
import { fetchProviderModels, isTauri, type RouteRule, type RouteTargetInput } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import { brandColor } from '../utils/brand'
import PageHeader from '../components/PageHeader.vue'
import FormModal from '../components/FormModal.vue'

const store = useRoutingStore()
const providers = useProvidersStore()
const { guard } = useGuardedAction()

const loadPage = guard(() => Promise.all([store.load(), providers.load()]), { error: '加载失败' })
onMounted(loadPage)

const strategyText: Record<string, string> = { weighted: '加权随机', 'round-robin': '轮询', fallback: '故障转移', 'least-used': '最少使用' }
// 策略 chip 配色（原型 st-fb/st-wt/st-rr；least-used 沿用原 NTag error 语义补一格）
const stChipClass: Record<string, string> = { fallback: 'st-fb', weighted: 'st-wt', 'round-robin': 'st-rr', 'least-used': 'st-lu' }
const strategyOptions = [
  { label: '故障转移（主→备，按顺序）', value: 'fallback' },
  { label: '加权随机（按 weight 比例分配）', value: 'weighted' },
  { label: '轮询（轮转起点，故障转移按顺序）', value: 'round-robin' },
  { label: '最少使用（按累计成功调用升序）', value: 'least-used' },
]

const providerOptions = computed(() => providers.list.map((p) => ({ label: p.name, value: p.id })))
const providerName = (id: string) => providers.list.find((p) => p.id === id)?.name || id

// ===== 页头汇总与策略筛选 =====
const enabledCount = computed(() => store.list.filter((r) => r.enabled).length)
const disabledCount = computed(() => store.list.filter((r) => !r.enabled).length)
// 策略摘要条：只列出列表中实际存在的策略（固定顺序），避免空芯片噪音
const STRATEGY_ORDER = ['fallback', 'weighted', 'round-robin', 'least-used']
const strategyChips = computed(() =>
  STRATEGY_ORDER.filter((s) => store.list.some((r) => r.strategy === s)).map((s) => ({
    value: s,
    label: strategyText[s] ?? s,
    count: store.list.filter((r) => r.strategy === s).length,
  })),
)
const filter = ref<string | null>(null) // null=全部；'disabled'=已停用；其余为策略值
function toggleFilter(v: string) {
  filter.value = filter.value === v ? null : v
}
const filtered = computed(() => {
  if (filter.value === 'disabled') return store.list.filter((r) => !r.enabled)
  if (filter.value) return store.list.filter((r) => r.strategy === filter.value)
  return store.list
})

// 加权策略节点占比：weight ÷ 总权重（总权重为 0 时全显 0%）
function weightPct(r: RouteRule, weight: number): number {
  const total = r.targets.reduce((n, t) => n + t.weight, 0)
  return total > 0 ? Math.round((weight / total) * 100) : 0
}

// ===== 路由编辑器（候选目标子列表留在表单内增删）=====
interface RouteForm {
  alias: string
  strategy: string
  enabled: boolean
  targets: { provider_id: string; model: string; weight: number }[]
}
function toPayload(ts: RouteForm['targets']): RouteTargetInput[] {
  return ts
    .filter((t) => t.model.trim())
    // weight 的 NInputNumber 清空后为 null：?? 1 兜底，避免 null 直传 Rust 命令
    .map((t) => ({ provider_id: t.provider_id, model: t.model.trim(), weight: t.weight ?? 1 }))
}
const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<RouteRule, RouteForm>({
  blank: () => ({
    alias: '',
    strategy: 'fallback',
    enabled: true,
    targets: providers.list.length ? [{ provider_id: providers.list[0].id, model: '', weight: 10 }] : [],
  }),
  fill: (r) => ({
    alias: r.alias,
    strategy: r.strategy,
    enabled: r.enabled,
    targets: r.targets.map((t) => ({ provider_id: t.provider_id, model: t.model, weight: t.weight })),
  }),
  validate: (f) => {
    if (!f.alias.trim()) return '请输入别名'
    if (!f.targets.filter((t) => t.model.trim()).length) return '至少一个目标，且需填模型名'
    return null
  },
  create: (f) => store.create(f.alias.trim(), f.strategy, toPayload(f.targets)),
  update: (id, f) => store.update(id, f.alias.trim(), f.strategy, f.enabled, toPayload(f.targets)),
  successText: { create: '已添加', update: '已更新' },
})
function addTarget() {
  const pid = providers.list[0]?.id || ''
  form.value.targets.push({ provider_id: pid, model: '', weight: 10 })
}
function removeTarget(i: number) {
  form.value.targets.splice(i, 1)
}

// ===== 拉取上游模型列表：按供应商缓存（重复点击即刷新），loading 也按供应商记录 =====
const message = useMessage()
const modelCache = reactive(new Map<string, string[]>())
const fetching = reactive(new Set<string>())
const modelOptions = (pid: string) => (modelCache.get(pid) ?? []).map((m) => ({ label: m, value: m }))
async function fetchModels(i: number) {
  const pid = form.value.targets[i]?.provider_id
  if (!pid || fetching.has(pid)) return
  fetching.add(pid)
  try {
    const models = await fetchProviderModels(pid)
    modelCache.set(pid, models)
    message.success(models.length ? `已获取 ${models.length} 个模型` : '上游未返回任何模型')
  } catch (e) {
    message.error(`获取模型失败：${e}`)
  } finally {
    fetching.delete(pid)
  }
}

// ===== 卡片动作 =====
// 启停开关：复用 update 全量提交（无独立 setEnabled 命令），提交后 store 内自动重载
const setEnabled = guard((r: RouteRule, enabled: boolean) =>
  store.update(
    r.id,
    r.alias,
    r.strategy,
    enabled,
    r.targets.map((t) => ({ provider_id: t.provider_id, model: t.model, weight: t.weight })),
  ),
)
const remove = guard((id: string) => store.remove(id), { success: '已删除' })
</script>

<template>
  <div class="w-full">
    <PageHeader
      title="模型路由"
      :description="`${store.list.length} 条别名规则 · ${enabledCount} 启用 · 未命中别名回退首个启用供应商`"
    >
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
        <NButton type="primary" :disabled="!providers.list.length" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>新增路由
        </NButton>
      </template>
    </PageHeader>

    <!-- 策略摘要条：点击筛选（再点取消） -->
    <div class="plat-strip">
      <button class="plat" :class="{ on: filter === null }" @click="filter = null">
        <b>全部</b> · {{ store.list.length }}
      </button>
      <button
        v-for="s in strategyChips"
        :key="s.value"
        class="plat"
        :class="{ on: filter === s.value }"
        :title="filter === s.value ? '取消筛选' : `只看「${s.label}」`"
        @click="toggleFilter(s.value)"
      >
        <b>{{ s.label }}</b> · {{ s.count }}
      </button>
      <button
        class="plat"
        :class="{ on: filter === 'disabled' }"
        :title="filter === 'disabled' ? '取消筛选' : '只看已停用'"
        @click="toggleFilter('disabled')"
      >
        <b>已停用</b> · {{ disabledCount }}
      </button>
      <span class="plat-hint">候选节点顺序即故障转移顺序 · 加权策略按百分比分流</span>
    </div>

    <NEmpty
      v-if="!filtered.length"
      :description="store.list.length ? '没有匹配的路由' : '还没有路由；客户端使用的模型名未配置时会回退到首个启用供应商'"
      class="mt-[60px]"
    />

    <!-- 路由卡列表：别名 + 策略 chip + 候选链 -->
    <div v-else class="rt-list">
      <div v-for="r in filtered" :key="r.id" class="app-card app-card--hover rt-card" :class="{ dim: !r.enabled }">
        <div class="ac-head rt-head">
          <span class="rt-alias mono">{{ r.alias }}</span>
          <span class="st-chip" :class="stChipClass[r.strategy]">{{ strategyText[r.strategy] || r.strategy }}</span>
          <span v-if="!r.enabled" class="rt-tag">停用</span>
          <span class="hd-right">
            <NSwitch :value="r.enabled" size="small" @update:value="(v) => setEnabled(r, v)" />
            <span class="ac-tools">
              <button class="tool" title="编辑" @click="openEdit(r)">
                <NIcon :component="CreateOutline" :size="15" />
              </button>
              <NPopconfirm @positive-click="remove(r.id)">
                <template #trigger>
                  <button class="tool danger" title="删除">
                    <NIcon :component="TrashOutline" :size="15" />
                  </button>
                </template>
                删除路由「{{ r.alias }}」？
              </NPopconfirm>
            </span>
          </span>
        </div>

        <!-- 候选链：故障转移带主/备徽标与箭头；加权带占比；轮询/最少使用纯节点 -->
        <div class="rt-chain">
          <template v-for="(t, i) in r.targets" :key="i">
            <div class="rt-node">
              <span v-if="r.strategy === 'fallback'" class="pos-badge" :class="{ alt: i > 0 }">
                {{ i === 0 ? '主' : '备 ' + i }}
              </span>
              <i class="rt-dot" :style="{ background: brandColor(providerName(t.provider_id)) }" />
              <b>{{ providerName(t.provider_id) }}</b>
              <span class="mdl mono">{{ t.model }}</span>
              <span v-if="r.strategy === 'weighted'" class="wpct mono">{{ weightPct(r, t.weight) }}%</span>
            </div>
            <span v-if="r.strategy === 'fallback' && i < r.targets.length - 1" class="rt-arrow">
              <NIcon :component="ArrowForwardOutline" :size="14" />
            </span>
          </template>
        </div>
      </div>
    </div>

    <!-- 编辑器 -->
    <FormModal
      v-model:show="show"
      :title="editing ? '编辑路由' : '新增路由'"
      width="620px"
      :saving="saving"
      :save-text="editing ? '保存' : '添加'"
      @save="save"
    >
      <NFormItem label="模型别名"><NInput v-model:value="form.alias" placeholder="客户端使用的模型名，如 gpt-4o / smart" /></NFormItem>
      <NFormItem label="策略"><NSelect v-model:value="form.strategy" :options="strategyOptions" /></NFormItem>
      <NFormItem v-if="editing" label="启用"><NSwitch v-model:value="form.enabled" /></NFormItem>

      <div class="mb-2 mt-3.5 flex items-center justify-between text-[13px] text-muted">
        <span>候选目标（顺序即故障转移顺序）</span>
        <NButton size="small" quaternary @click="addTarget">
          <template #icon><NIcon :component="AddCircleOutline" /></template>添加
        </NButton>
      </div>
      <div v-for="(t, i) in form.targets" :key="i" class="mb-2 flex items-center gap-2">
        <NSelect v-model:value="t.provider_id" :options="providerOptions" size="small" style="width: 160px" placeholder="供应商" />
        <NSelect
          v-model:value="t.model"
          :options="modelOptions(t.provider_id)"
          size="small"
          style="flex: 1"
          placeholder="选择或输入上游模型名"
          filterable
          tag
          clearable
        />
        <NInputNumber v-model:value="t.weight" size="small" style="width: 90px" :min="0" placeholder="权重" />
        <NButton
          size="small"
          quaternary
          circle
          title="拉取该供应商的模型列表"
          :disabled="!t.provider_id"
          :loading="fetching.has(t.provider_id)"
          @click="fetchModels(i)"
        >
          <template #icon><NIcon :component="CloudDownloadOutline" /></template>
        </NButton>
        <NButton size="small" quaternary circle @click="removeTarget(i)">
          <template #icon><NIcon :component="RemoveCircleOutline" /></template>
        </NButton>
      </div>
    </FormModal>
  </div>
</template>

<style scoped>
/* ==================== 路由卡（原型 docs/ui-prototype.html 同款） ==================== */
.rt-list {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.rt-card.dim {
  opacity: 0.55;
}
.rt-head {
  flex-wrap: wrap;
  row-gap: 8px;
}
.rt-alias {
  font-size: 14.5px;
  font-weight: 700;
  color: var(--accent);
  background: var(--accent-tint);
  border-radius: 10px;
  padding: 4px 12px;
  white-space: nowrap;
}
.st-chip {
  font-size: 10.5px;
  font-weight: 600;
  padding: 3px 9px;
  border-radius: var(--radius-pill);
  white-space: nowrap;
  flex: none;
}
.st-fb {
  color: var(--warning);
  background: var(--warning-tint);
}
.st-wt {
  color: var(--accent);
  background: var(--accent-tint);
}
.st-rr {
  color: var(--success);
  background: var(--success-tint);
}
.st-lu {
  color: var(--error);
  background: var(--error-tint);
}
.rt-tag {
  font-size: 10.5px;
  font-weight: 600;
  padding: 3px 9px;
  border-radius: var(--radius-pill);
  color: var(--text-faint);
  background: var(--surface-2);
  white-space: nowrap;
  flex: none;
}
.rt-chain {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.rt-node {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 7px 11px;
  border-radius: 10px;
  max-width: 100%;
  border: 1px solid var(--glass-border);
  background: var(--surface-2);
  font-size: 12.5px;
  color: var(--text-default);
}
.rt-node b {
  font-weight: 600;
  color: var(--text-strong);
  white-space: nowrap;
}
.rt-node .mdl {
  font-size: 11.5px;
  color: var(--text-faint);
}
.rt-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
}
.pos-badge {
  font-size: 10px;
  line-height: 1;
  font-weight: 700;
  padding: 3px 6px;
  border-radius: 6px;
  background: var(--success-tint);
  color: var(--success);
  flex: none;
}
.pos-badge.alt {
  background: var(--warning-tint);
  color: var(--warning);
}
.wpct {
  font-size: 11px;
  font-weight: 700;
  color: var(--accent);
  flex: none;
}
.rt-arrow {
  color: var(--text-faint);
  flex: none;
  display: inline-flex;
}
</style>
