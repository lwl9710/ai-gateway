<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  NButton, NIcon, NGrid, NGridItem, NSwitch, NSpin, NSpace,
  NModal, NInput, NSelect, NInputNumber, NFormItem, NPopconfirm, NTag, useMessage,
} from 'naive-ui'
import { AddOutline, LockClosedOutline, CreateOutline, TrashOutline, BanOutline, PowerOutline } from '@vicons/ionicons5'
import { useProvidersStore, useEnvironmentsStore } from '../stores'
import { isTauri, type Provider, type ProviderKey, listProviderKeys, addProviderKey, deleteProviderKey, disableProviderKey, enableProviderKey } from '../api'
import { useCountdown } from '../composables/useNow'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import PageHeader from '../components/PageHeader.vue'
import StatusPill from '../components/StatusPill.vue'
import KeyPoolBar from '../components/KeyPoolBar.vue'
import FormModal from '../components/FormModal.vue'

const store = useProvidersStore()
const environments = useEnvironmentsStore()
const message = useMessage()
const { guard } = useGuardedAction()
const cd = useCountdown() // 冷却倒计时：随全局秒级 tick 自刷新

const loadPage = guard(() => Promise.all([store.load(), environments.load()]), { error: '加载失败' })
onMounted(loadPage)

const protoOptions = [
  { label: 'OpenAI 格式', value: 'openai' },
  { label: 'Anthropic 格式', value: 'anthropic' },
]
const environmentOptions = computed(() => environments.list.map((f) => ({ label: f.name, value: f.id })))

// ===== 添加 / 编辑供应商 =====
interface ProviderForm { id: string; name: string; protocol: string; base_url: string; weight: number; timeout_ms: number; environment_id: string | null }
const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<Provider, ProviderForm>({
  blank: () => ({ id: '', name: '', protocol: 'openai', base_url: '', weight: 1, timeout_ms: 0, environment_id: null }),
  fill: (p) => ({ id: p.id, name: p.name, protocol: p.protocol, base_url: p.base_url, weight: p.weight, timeout_ms: p.timeout_ms, environment_id: p.environment_id }),
  validate: (f) => (!f.name.trim() || !f.base_url.trim() ? '请填写名称与 BaseURL' : null),
  create: (f) => store.create(f.name.trim(), f.protocol, f.base_url.trim(), f.environment_id),
  update: (id, f) => store.update(id, f.name.trim(), f.protocol, f.base_url.trim(), f.weight, f.timeout_ms, f.environment_id),
  successText: { create: '已添加，记得「设置密钥」', update: '供应商已更新' },
})
// 超时 = 0 表示不限超时（后端不设 per-request timeout）
const noTimeout = computed({
  get: () => form.value.timeout_ms === 0,
  set: (v: boolean) => { form.value.timeout_ms = v ? 0 : 60000 },
})

// ===== 卡片动作 =====
const setEnabled = guard((id: string, enabled: boolean) => store.setEnabled(id, enabled))
const remove = guard((id: string) => store.remove(id), { success: '已删除' })
const reactivate = guard((p: Provider) => store.reactivate(p.id).then(() => p), {
  success: (p) => `${p.name} 冷却密钥已重置为可用`,
})

// ===== 密钥管理（多把）=====
const showKey = ref(false)
const keyTarget = ref<{ id: string; name: string } | null>(null)
const keyList = ref<ProviderKey[]>([])
const keyLoading = ref(false)
const newLabel = ref('')
const newKey = ref('')

const loadKeys = guard(async () => {
  keyList.value = await listProviderKeys(keyTarget.value!.id)
}, { busy: keyLoading, error: '加载失败' })

function openKey(p: Provider) {
  keyTarget.value = { id: p.id, name: p.name }
  newLabel.value = ''
  newKey.value = ''
  keyList.value = []
  showKey.value = true
  loadKeys()
}
async function reloadAfterKey() {
  await loadKeys()
  await store.load()
}
const addKey = guard(async () => {
  await addProviderKey(keyTarget.value!.id, newLabel.value.trim(), newKey.value.trim())
  newLabel.value = ''
  newKey.value = ''
}, { success: '密钥已添加（加密入库）', error: '添加失败', after: reloadAfterKey })
function onAddKey() {
  if (!keyTarget.value || !newKey.value.trim()) {
    message.warning('请输入密钥')
    return
  }
  addKey()
}
const removeKey = guard((id: string) => deleteProviderKey(id), { success: '密钥已删除', after: reloadAfterKey })
const disableKey = guard((id: string) => disableProviderKey(id), { success: '密钥已禁用', after: reloadAfterKey })
const enableKey = guard((id: string) => enableProviderKey(id), { success: '密钥已启用', after: reloadAfterKey })
</script>

<template>
  <div class="page">
    <PageHeader title="供应商" :description="`上游账号与密钥池（共 ${store.list.length} 个）`">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
        <NButton type="primary" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>添加供应商
        </NButton>
      </template>
    </PageHeader>

    <div v-if="store.loading && !store.list.length" class="page-loading"><NSpin /></div>
    <NGrid v-else cols="1 m:2" responsive="screen" :x-gap="12" :y-gap="12">
      <NGridItem v-for="p in store.list" :key="p.id">
        <div class="app-card app-card--hover" :class="{ off: !p.enabled }">
          <div class="pcard-head">
            <div class="ph-left">
              <span class="pname">{{ p.name }}</span>
              <StatusPill :status="p.protocol" domain="protocol" />
              <NTag
                v-if="p.environment_name"
                class="env-tag"
                size="small"
                :bordered="false"
                type="info"
                title="出站请求头环境"
              >环境 · {{ p.environment_name }}</NTag>
            </div>
            <NSwitch :value="p.enabled" size="small" @update:value="(v) => setEnabled(p.id, v)" />
          </div>

          <div class="url mono">{{ p.base_url }}</div>

          <div class="keypool">
            <KeyPoolBar :active="p.active_keys" :cooldown="p.cooldown_keys" :disabled="p.disabled_keys" :height="9" />
            <div class="legend">
              <span class="lg lg-ok"><i class="d d-ok" />可用 {{ p.active_keys }}</span>
              <span class="lg lg-warn"><i class="d d-warn" />冷却 {{ p.cooldown_keys }}<span v-if="cd(p.cooldown_until) > 0"> · {{ cd(p.cooldown_until) }}s</span></span>
              <span class="lg lg-off"><i class="d d-off" />禁用 {{ p.disabled_keys }}</span>
              <span class="lg">权重 {{ p.weight }}</span>
              <span class="lg">超时 {{ p.timeout_ms > 0 ? Math.round(p.timeout_ms / 1000) + 's' : '不限' }}</span>
              <NButton v-if="p.cooldown_keys" size="tiny" quaternary @click="reactivate(p)">重置</NButton>
            </div>
          </div>

          <div class="pcard-foot">
            <NButton size="small" @click="openKey(p)">
              <template #icon><NIcon :component="LockClosedOutline" /></template>设置密钥
            </NButton>
            <NButton size="small" tertiary @click="openEdit(p)">
              <template #icon><NIcon :component="CreateOutline" /></template>编辑
            </NButton>
            <NPopconfirm @positive-click="remove(p.id)">
              <template #trigger>
                <NButton size="small" tertiary type="error">
                  <template #icon><NIcon :component="TrashOutline" /></template>删除
                </NButton>
              </template>
              确认删除该供应商及其密钥？
            </NPopconfirm>
          </div>
        </div>
      </NGridItem>
    </NGrid>

    <!-- 添加 / 编辑 -->
    <FormModal
      v-model:show="show"
      :title="editing ? '编辑供应商' : '添加供应商'"
      :saving="saving"
      :save-text="editing ? '保存' : '添加'"
      @save="save"
    >
      <NFormItem label="名称"><NInput v-model:value="form.name" placeholder="如 OpenAI / Anthropic / DeepSeek" /></NFormItem>
      <NFormItem label="协议"><NSelect v-model:value="form.protocol" :options="protoOptions" /></NFormItem>
      <NFormItem label="BaseURL"><NInput v-model:value="form.base_url" placeholder="OpenAI: https://api.openai.com/v1" /></NFormItem>
      <NFormItem label="环境">
        <NSelect
          v-model:value="form.environment_id"
          :options="environmentOptions"
          clearable
          placeholder="不使用环境"
        />
      </NFormItem>
      <template v-if="editing">
        <NFormItem label="权重"><NInputNumber v-model:value="form.weight" :min="0" /></NFormItem>
        <NFormItem label="超时">
          <template v-if="noTimeout">
            <NTag size="small" :bordered="false" type="info">不限（长连接 / 长流式）</NTag>
            <NButton size="tiny" quaternary class="timeout-btn" @click="noTimeout = false">设限</NButton>
          </template>
          <template v-else>
            <NInputNumber v-model:value="form.timeout_ms" :min="1000" :step="1000" />
            <span class="timeout-unit">ms</span>
            <NButton size="tiny" quaternary class="timeout-btn" @click="noTimeout = true">不限</NButton>
          </template>
        </NFormItem>
      </template>
    </FormModal>

    <!-- 密钥管理 -->
    <NModal v-model:show="showKey" preset="card" style="width: 560px" :title="`${keyTarget?.name} · 密钥管理`">
      <NTag size="small" :bordered="false" type="info">AES-256-GCM 加密落盘，可添加多把用于密钥级故障转移</NTag>

      <div class="key-list">
        <div v-if="keyLoading" class="key-empty-row">加载中…</div>
        <div v-else-if="!keyList.length" class="key-empty-row">暂无密钥，在下方添加</div>
        <div v-for="k in keyList" :key="k.id" class="key-row">
          <div class="key-row-main">
            <span class="key-label">{{ k.label || '默认' }}</span>
            <span v-if="k.masked" class="key-masked mono">{{ k.masked }}</span>
            <StatusPill :status="k.status" domain="key" />
            <span v-if="k.status === 'cooldown' && cd(k.cooldown_until) > 0" class="key-secs">{{ cd(k.cooldown_until) }}s</span>
            <span class="key-meta">已用 {{ k.usage_count }} 次</span>
          </div>
          <div class="key-row-actions">
            <NPopconfirm v-if="k.status !== 'disabled'" @positive-click="disableKey(k.id)">
              <template #trigger>
                <NButton size="tiny" quaternary title="禁用">
                  <template #icon><NIcon :component="BanOutline" /></template>
                </NButton>
              </template>
              确认禁用该密钥？禁用后不再参与转发，可随时重新启用。
            </NPopconfirm>
            <NButton v-else size="tiny" quaternary title="启用" @click="enableKey(k.id)">
              <template #icon><NIcon :component="PowerOutline" /></template>
            </NButton>
            <NPopconfirm @positive-click="removeKey(k.id)">
              <template #trigger>
                <NButton size="tiny" quaternary type="error"><template #icon><NIcon :component="TrashOutline" /></template></NButton>
              </template>
              确认删除该密钥？
            </NPopconfirm>
          </div>
        </div>
      </div>

      <div class="key-add">
        <NInput v-model:value="newLabel" placeholder="标签（可选）" size="small" style="width: 150px" />
        <NInput v-model:value="newKey" type="password" show-password-on="click" placeholder="sk-..." size="small" style="flex: 1" />
        <NButton size="small" type="primary" @click="onAddKey"><template #icon><NIcon :component="AddOutline" /></template>添加</NButton>
      </div>

      <template #footer>
        <NSpace justify="end">
          <NButton @click="showKey = false">关闭</NButton>
        </NSpace>
      </template>
    </NModal>
  </div>
</template>

<style scoped>
.page {
  width: 100%;
}
.page-loading {
  display: flex;
  justify-content: center;
  padding: 90px 0;
}
.off {
  opacity: 0.55;
}
.pcard-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.ph-left {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
.pname {
  font-size: 15px;
  font-weight: 700;
  color: var(--text-strong);
}
.url {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.keypool {
  display: flex;
  flex-direction: column;
  gap: 9px;
}
.legend {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
  font-size: 12px;
  color: var(--text-muted);
}
.lg {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.d {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  display: inline-block;
}
.d-ok {
  background: var(--success);
}
.d-warn {
  background: var(--warning);
}
.d-off {
  background: var(--text-faint);
}
.pcard-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  border-top: 1px solid var(--border-hairline);
  margin-top: 2px;
  padding-top: 14px;
}
.timeout-btn {
  margin-left: 8px;
}
.timeout-unit {
  margin-left: 6px;
  font-size: 12px;
  color: var(--text-muted);
}
.key-list {
  margin-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 240px;
  overflow: auto;
}
.key-empty-row {
  opacity: 0.5;
  font-size: 13px;
  padding: 8px 0;
}
.key-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 11px;
  border-radius: var(--radius-control);
  background: var(--surface-1);
}
.key-row-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.key-row-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}
.key-label {
  font-weight: 600;
  font-size: 13px;
  color: var(--text-strong);
}
.key-masked {
  font-size: 12px;
  color: var(--text-muted);
}
.key-secs {
  font-size: 11px;
  color: var(--warning);
  font-variant-numeric: tabular-nums;
}
.key-meta {
  font-size: 11px;
  color: var(--text-faint);
}
.key-add {
  margin-top: 14px;
  display: flex;
  gap: 8px;
  align-items: center;
}
</style>
