<script setup lang="ts">
import { onMounted, computed } from 'vue'
import {
  NIcon, NSpace, NTag, NButton, NInput, NSelect, NInputNumber,
  NSwitch, NFormItem, NPopconfirm, NEmpty,
} from 'naive-ui'
import { AddOutline, ArrowForwardOutline, CreateOutline, TrashOutline, AddCircleOutline, RemoveCircleOutline } from '@vicons/ionicons5'
import { useRoutingStore, useProvidersStore } from '../stores'
import { isTauri, type RouteRule, type RouteTargetInput } from '../api'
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
const strategyType: Record<string, 'info' | 'success' | 'warning' | 'error'> = {
  weighted: 'info',
  'round-robin': 'success',
  fallback: 'warning',
  'least-used': 'error',
}
const strategyOptions = [
  { label: '故障转移（主→备，按顺序）', value: 'fallback' },
  { label: '加权随机（按 weight 比例分配）', value: 'weighted' },
  { label: '轮询（轮转起点，故障转移按顺序）', value: 'round-robin' },
  { label: '最少使用（按累计成功调用升序）', value: 'least-used' },
]

const providerOptions = computed(() => providers.list.map((p) => ({ label: p.name, value: p.id })))
const providerName = (id: string) => providers.list.find((p) => p.id === id)?.name || id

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
    .map((t) => ({ provider_id: t.provider_id, model: t.model.trim(), weight: t.weight }))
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

const remove = guard((id: string) => store.remove(id), { success: '已删除' })
</script>

<template>
  <div class="page">
    <PageHeader title="模型路由" :description="`${store.list.length} 条路由（模型别名 → 候选）`">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览</NTag>
        <NButton type="primary" :disabled="!providers.list.length" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>新增路由
        </NButton>
      </template>
    </PageHeader>

    <NEmpty v-if="!store.list.length" description="还没有路由；客户端使用的模型名未配置时会回退到首个启用供应商" />

    <div class="rules">
      <div v-for="r in store.list" :key="r.id" class="rule">
        <div class="rh">
          <NSpace align="center" :size="10">
            <span class="al mono">{{ r.alias }}</span>
            <NTag size="small" round :bordered="false" :type="strategyType[r.strategy] || 'default'">
              {{ strategyText[r.strategy] || r.strategy }}
            </NTag>
            <NTag v-if="!r.enabled" size="small" round :bordered="false">停用</NTag>
          </NSpace>
          <NSpace :size="4">
            <NButton size="small" quaternary circle @click="openEdit(r)">
              <template #icon><NIcon :component="CreateOutline" /></template>
            </NButton>
            <NPopconfirm @positive-click="remove(r.id)">
              <template #trigger>
                <NButton size="small" quaternary circle type="error">
                  <template #icon><NIcon :component="TrashOutline" /></template>
                </NButton>
              </template>
              删除路由「{{ r.alias }}」？
            </NPopconfirm>
          </NSpace>
        </div>
        <div class="targets">
          <template v-for="(t, i) in r.targets" :key="i">
            <div class="target">
              <span class="dot" :style="{ background: brandColor(providerName(t.provider_id)) }" />
              <span class="prov">{{ providerName(t.provider_id) }}</span>
              <span class="model mono">{{ t.model }}</span>
              <NTag v-if="r.strategy === 'fallback'" size="tiny" round :bordered="false" :type="i === 0 ? 'success' : 'warning'">
                {{ i === 0 ? '主' : '备' + i }}
              </NTag>
              <NTag v-else size="tiny" round :bordered="false">权重 {{ t.weight }}</NTag>
            </div>
            <NIcon v-if="r.strategy === 'fallback' && i < r.targets.length - 1" :component="ArrowForwardOutline" class="arrow" />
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

      <div class="tedit-head">
        <span>候选目标（顺序即故障转移顺序）</span>
        <NButton size="small" quaternary @click="addTarget">
          <template #icon><NIcon :component="AddCircleOutline" /></template>添加
        </NButton>
      </div>
      <div v-for="(t, i) in form.targets" :key="i" class="trow">
        <NSelect v-model:value="t.provider_id" :options="providerOptions" size="small" style="width: 160px" placeholder="供应商" />
        <NInput v-model:value="t.model" size="small" style="flex: 1" placeholder="上游模型名" />
        <NInputNumber v-model:value="t.weight" size="small" style="width: 90px" :min="0" placeholder="权重" />
        <NButton size="small" quaternary circle @click="removeTarget(i)">
          <template #icon><NIcon :component="RemoveCircleOutline" /></template>
        </NButton>
      </div>
    </FormModal>
  </div>
</template>

<style scoped>
.page {
  width: 100%;
}
.rules {
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.rule {
  background: var(--surface-elevated);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-card);
  padding: 18px 20px;
  transition: box-shadow 0.2s ease;
}
.rule:hover {
  box-shadow: var(--shadow-card-hover);
}
.rh {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 14px;
}
.al {
  font-size: 15px;
  font-weight: 700;
  padding: 4px 12px;
  border-radius: var(--radius-control);
  background: var(--accent-tint);
  color: var(--accent);
  border: 1px solid var(--accent-tint-strong);
}
.targets {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.target {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  background: var(--surface-1);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-card);
  font-size: 13px;
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
}
.prov {
  font-weight: 600;
  color: var(--text-default);
}
.model {
  opacity: 0.65;
  font-size: 12px;
}
.arrow {
  opacity: 0.4;
}
.tedit-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 14px 0 8px;
  font-size: 13px;
  color: var(--text-muted);
}
.trow {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
</style>
