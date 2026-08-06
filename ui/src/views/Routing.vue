<script setup lang="ts">
import { onMounted, ref, computed } from 'vue'
import {
  NCard, NIcon, NSpace, NTag, NButton, NModal, NInput, NSelect, NInputNumber,
  NSwitch, NFormItem, NPopconfirm, NEmpty, useMessage,
} from 'naive-ui'
import { GitBranchOutline, ArrowForwardOutline, AddOutline, CreateOutline, TrashOutline, AddCircleOutline, RemoveCircleOutline } from '@vicons/ionicons5'
import { useRoutingStore, useProvidersStore } from '../stores'
import { isTauri, type RouteRule, type RouteTargetInput } from '../api'

const store = useRoutingStore()
const providers = useProvidersStore()
const message = useMessage()
onMounted(() => {
  store.load()
  providers.load()
})

const strategyText: Record<string, string> = { weighted: '权重', 'round-robin': '轮询', fallback: '故障转移' }
const strategyType: Record<string, 'info' | 'success' | 'warning'> = {
  weighted: 'info', 'round-robin': 'success', fallback: 'warning',
}
const strategyOptions = [
  { label: '故障转移（主→备，按顺序）', value: 'fallback' },
  { label: '权重（按 weight 分配）', value: 'weighted' },
  { label: '轮询', value: 'round-robin' },
]
const dotColors: Record<string, string> = { OpenAI: '#10a37f', Anthropic: '#d97757', DeepSeek: '#4d6bfe' }
const dotColor = (n: string) => dotColors[n] || '#5b8def'

const providerOptions = computed(() => providers.list.map((p) => ({ label: p.name, value: p.id })))
const providerName = (id: string) => providers.list.find((p) => p.id === id)?.name || id

// 编辑器
interface T { provider_id: string; model: string; weight: number }
const showEdit = ref(false)
const editingId = ref<string | null>(null)
const alias = ref('')
const strategy = ref('fallback')
const enabled = ref(true)
const targets = ref<T[]>([])

function openAdd() {
  editingId.value = null
  alias.value = ''
  strategy.value = 'fallback'
  enabled.value = true
  targets.value = providers.list.length ? [{ provider_id: providers.list[0].id, model: '', weight: 10 }] : []
  showEdit.value = true
}
function openEdit(r: RouteRule) {
  editingId.value = r.id
  alias.value = r.alias
  strategy.value = r.strategy
  enabled.value = r.enabled
  targets.value = r.targets.map((t) => ({ provider_id: t.provider_id, model: t.model, weight: t.weight }))
  showEdit.value = true
}
function addTarget() {
  const pid = providers.list[0]?.id || ''
  targets.value.push({ provider_id: pid, model: '', weight: 10 })
}
function removeTarget(i: number) {
  targets.value.splice(i, 1)
}
async function save() {
  if (!alias.value.trim()) return message.warning('请输入别名')
  const clean = targets.value.filter((t) => t.model.trim())
  if (!clean.length) return message.warning('至少一个目标，且需填模型名')
  const payload: RouteTargetInput[] = clean.map((t) => ({ provider_id: t.provider_id, model: t.model.trim(), weight: t.weight }))
  try {
    if (editingId.value) {
      await store.update(editingId.value, alias.value.trim(), strategy.value, enabled.value, payload)
      message.success('已更新')
    } else {
      await store.create(alias.value.trim(), strategy.value, payload)
      message.success('已添加')
    }
    showEdit.value = false
  } catch (e) {
    message.error('保存失败：' + String(e))
  }
}
async function remove(r: RouteRule) {
  await store.remove(r.id)
  message.success('已删除')
}
</script>

<template>
  <div class="page">
    <div class="head">
      <NSpace align="center">
        <NIcon :component="GitBranchOutline" size="20" />
        <span class="muted">{{ store.list.length }} 条路由（模型别名 → 候选）</span>
      </NSpace>
      <NButton type="primary" :disabled="!providers.list.length" @click="openAdd">
        <template #icon><NIcon :component="AddOutline" /></template>新增路由
      </NButton>
    </div>

    <NEmpty v-if="!store.list.length" description="还没有路由；客户端使用的模型名未配置时会回退到首个启用供应商" />

    <div class="rules">
      <NCard v-for="r in store.list" :key="r.id" :bordered="false" class="rule" content-style="padding:16px 20px">
        <div class="rh">
          <NSpace align="center" :size="10">
            <span class="al mono">{{ r.alias }}</span>
            <NTag size="small" round :bordered="false" :type="strategyType[r.strategy] || 'default'">{{ strategyText[r.strategy] || r.strategy }}</NTag>
            <NTag v-if="!r.enabled" size="small" round :bordered="false">停用</NTag>
          </NSpace>
          <NSpace :size="4">
            <NButton size="small" quaternary circle @click="openEdit(r)"><template #icon><NIcon :component="CreateOutline" /></template></NButton>
            <NPopconfirm @positive-click="remove(r)">
              <template #trigger><NButton size="small" quaternary circle type="error"><template #icon><NIcon :component="TrashOutline" /></template></NButton></template>
              删除路由「{{ r.alias }}」？
            </NPopconfirm>
          </NSpace>
        </div>
        <div class="targets">
          <template v-for="(t, i) in r.targets" :key="i">
            <div class="target">
              <span class="dot" :style="{ background: dotColor(providerName(t.provider_id)) }"></span>
              <span class="prov">{{ providerName(t.provider_id) }}</span>
              <span class="model mono">{{ t.model }}</span>
              <NTag v-if="r.strategy === 'fallback'" size="tiny" round :bordered="false" :type="i === 0 ? 'success' : 'warning'">{{ i === 0 ? '主' : '备' + i }}</NTag>
              <NTag v-else size="tiny" round :bordered="false">权重 {{ t.weight }}</NTag>
            </div>
            <NIcon v-if="r.strategy === 'fallback' && i < r.targets.length - 1" :component="ArrowForwardOutline" class="arrow" />
          </template>
        </div>
      </NCard>
    </div>

    <!-- 编辑器 -->
    <NModal v-model:show="showEdit" preset="card" style="width:620px" :title="editingId ? '编辑路由' : '新增路由'">
      <NFormItem label="模型别名"><NInput v-model:value="alias" placeholder="客户端使用的模型名，如 gpt-4o / smart" /></NFormItem>
      <NFormItem label="策略" style="margin-top:10px"><NSelect v-model:value="strategy" :options="strategyOptions" /></NFormItem>
      <NFormItem v-if="editingId" label="启用" style="margin-top:10px"><NSwitch v-model:value="enabled" /></NFormItem>

      <div class="tedit-head"><span>候选目标（顺序即故障转移顺序）</span><NButton size="small" quaternary @click="addTarget"><template #icon><NIcon :component="AddCircleOutline" /></template>添加</NButton></div>
      <div v-for="(t, i) in targets" :key="i" class="trow">
        <NSelect v-model:value="t.provider_id" :options="providerOptions" size="small" style="width:160px" placeholder="供应商" />
        <NInput v-model:value="t.model" size="small" style="flex:1" placeholder="上游模型名" />
        <NInputNumber v-model:value="t.weight" size="small" style="width:90px" :min="0" placeholder="权重" />
        <NButton size="small" quaternary circle @click="removeTarget(i)"><template #icon><NIcon :component="RemoveCircleOutline" /></template></NButton>
      </div>

      <template #footer>
        <NSpace justify="end">
          <NButton @click="showEdit = false">取消</NButton>
          <NButton type="primary" @click="save">{{ editingId ? '保存' : '添加' }}</NButton>
        </NSpace>
      </template>
    </NModal>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }
.muted { opacity: 0.7; font-size: 14px; }
.rules { display: flex; flex-direction: column; gap: 12px; }
.rh { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; }
.al { font-size: 16px; font-weight: 700; padding: 4px 12px; border-radius: 8px; background: var(--accent-tint); color: var(--accent, #5b8def); border: 1px solid var(--accent-tint-strong); }
.targets { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.target { display: inline-flex; align-items: center; gap: 10px; padding: 8px 12px; background: var(--surface-1); border: 1px solid var(--border-subtle); border-radius: 10px; font-size: 13px; }
.dot { width: 8px; height: 8px; border-radius: 50%; }
.prov { font-weight: 600; }
.model { opacity: 0.7; font-size: 12px; }
.arrow { opacity: 0.5; }
.tedit-head { display: flex; align-items: center; justify-content: space-between; margin: 14px 0 8px; font-size: 13px; opacity: 0.7; }
.trow { display: flex; align-items: center; gap: 8px; margin-bottom: 8px; }
:deep(.mono) { font-family: 'JetBrains Mono', Consolas, monospace; }
</style>
