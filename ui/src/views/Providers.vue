<script setup lang="ts">
import { onMounted, ref } from 'vue'
import {
  NCard, NButton, NIcon, NSpace, NTag, NGrid, NGridItem, NSwitch,
  NModal, NInput, NSelect, NInputNumber, NFormItem, NPopconfirm, useMessage,
} from 'naive-ui'
import { AddOutline, ServerOutline, LockClosedOutline, CreateOutline, TrashOutline } from '@vicons/ionicons5'
import { useProvidersStore } from '../stores'
import { isTauri, type Provider } from '../api'

const store = useProvidersStore()
const message = useMessage()
onMounted(() => store.load())

const protoOptions = [
  { label: 'OpenAI 格式', value: 'openai' },
  { label: 'Anthropic 格式', value: 'anthropic' },
]
const protoText: Record<string, string> = { openai: 'OpenAI 格式', anthropic: 'Anthropic 格式' }
const cooldownSecs = (p: Provider) => (p.cooldown_until ? Math.max(0, Math.ceil(p.cooldown_until - Date.now() / 1000)) : 0)

// 添加 / 编辑
const showEdit = ref(false)
const editing = ref<Provider | null>(null)
const form = ref({ id: '', name: '', protocol: 'openai', base_url: '', weight: 1, timeout_ms: 60000 })

function openAdd() {
  editing.value = null
  form.value = { id: '', name: '', protocol: 'openai', base_url: '', weight: 1, timeout_ms: 60000 }
  showEdit.value = true
}
function openEdit(p: Provider) {
  editing.value = p
  form.value = { id: p.id, name: p.name, protocol: p.protocol, base_url: p.base_url, weight: 1, timeout_ms: 60000 }
  showEdit.value = true
}
async function save() {
  if (!form.value.name.trim() || !form.value.base_url.trim()) {
    message.warning('请填写名称与 BaseURL')
    return
  }
  if (editing.value) {
    await store.update(form.value.id, form.value.name.trim(), form.value.protocol, form.value.base_url.trim(), form.value.weight, form.value.timeout_ms)
    message.success('供应商已更新')
  } else {
    await store.create(form.value.name.trim(), form.value.protocol, form.value.base_url.trim())
    message.success('已添加，记得「设置密钥」')
  }
  showEdit.value = false
}

// 设置密钥
const showKey = ref(false)
const keyTarget = ref<{ id: string; name: string } | null>(null)
const keyValue = ref('')
function openKey(p: Provider) {
  keyTarget.value = { id: p.id, name: p.name }
  keyValue.value = ''
  showKey.value = true
}
async function saveKey() {
  if (!keyTarget.value || !keyValue.value.trim()) {
    message.warning('请输入密钥')
    return
  }
  await store.setKey(keyTarget.value.id, keyValue.value.trim())
  message.success(`${keyTarget.value.name} 密钥已更新（加密入库）`)
  showKey.value = false
}
async function remove(p: Provider) {
  await store.remove(p.id)
  message.success('已删除')
}
async function reactivate(p: Provider) {
  await store.reactivate(p.id)
  message.success(`${p.name} 冷却密钥已重置为可用`)
}
</script>

<template>
  <div class="page">
    <div class="head">
      <NSpace align="center">
        <NIcon :component="ServerOutline" size="20" />
        <span class="muted">共 {{ store.list.length }} 个供应商</span>
        <NTag v-if="!isTauri" size="tiny" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
      </NSpace>
      <NButton type="primary" @click="openAdd">
        <template #icon><NIcon :component="AddOutline" /></template>添加供应商
      </NButton>
    </div>

    <NGrid cols="1 m:2" responsive="screen" :x-gap="16" :y-gap="16">
      <NGridItem v-for="p in store.list" :key="p.id">
        <NCard>
          <template #header>
            <div class="card-head">
              <NSpace align="center">
                <span class="name">{{ p.name }}</span>
                <NTag size="small" round :bordered="false" type="info">{{ protoText[p.protocol] || p.protocol }}</NTag>
                <NTag size="small" round :bordered="false" :type="p.enabled ? 'success' : 'default'">{{ p.enabled ? '启用' : '停用' }}</NTag>
              </NSpace>
              <NSwitch :value="p.enabled" size="small" @update:value="(v) => store.setEnabled(p.id, v)" />
            </div>
          </template>
          <div class="url mono">{{ p.base_url }}</div>
          <div class="keys">
            <NTag size="small" round :bordered="false" type="success">可用 {{ p.active_keys }}</NTag>
            <NTag v-if="p.cooldown_keys" size="small" round :bordered="false" type="warning">
              冷却 {{ p.cooldown_keys }}<span v-if="cooldownSecs(p) > 0"> · {{ cooldownSecs(p) }}s</span>
            </NTag>
            <NButton v-if="p.cooldown_keys" size="tiny" quaternary @click="reactivate(p)">重置</NButton>
            <NTag v-if="p.disabled_keys" size="small" round :bordered="false" type="default">禁用 {{ p.disabled_keys }}</NTag>
          </div>
          <template #action>
            <NSpace justify="end">
              <NButton size="small" @click="openKey(p)"><template #icon><NIcon :component="LockClosedOutline" /></template>设置密钥</NButton>
              <NButton size="small" tertiary @click="openEdit(p)"><template #icon><NIcon :component="CreateOutline" /></template>编辑</NButton>
              <NPopconfirm @positive-click="remove(p)">
                <template #trigger><NButton size="small" tertiary type="error"><template #icon><NIcon :component="TrashOutline" /></template>删除</NButton></template>
                确认删除该供应商及其密钥？
              </NPopconfirm>
            </NSpace>
          </template>
        </NCard>
      </NGridItem>
    </NGrid>

    <!-- 添加 / 编辑 -->
    <NModal v-model:show="showEdit" preset="card" style="width:520px" :title="editing ? '编辑供应商' : '添加供应商'">
      <NFormItem label="名称"><NInput v-model:value="form.name" placeholder="如 OpenAI / Anthropic / DeepSeek" /></NFormItem>
      <NFormItem label="协议" style="margin-top:12px">
        <NSelect v-model:value="form.protocol" :options="protoOptions" />
      </NFormItem>
      <NFormItem label="BaseURL" style="margin-top:12px">
        <NInput v-model:value="form.base_url" placeholder="OpenAI: https://api.openai.com/v1" />
      </NFormItem>
      <template v-if="editing">
        <NFormItem label="权重" style="margin-top:12px"><NInputNumber v-model:value="form.weight" :min="0" /></NFormItem>
        <NFormItem label="超时(ms)" style="margin-top:12px"><NInputNumber v-model:value="form.timeout_ms" :min="1000" :step="1000" /></NFormItem>
      </template>
      <template #footer>
        <NSpace justify="end">
          <NButton @click="showEdit = false">取消</NButton>
          <NButton type="primary" @click="save">{{ editing ? '保存' : '添加' }}</NButton>
        </NSpace>
      </template>
    </NModal>

    <!-- 设置密钥 -->
    <NModal v-model:show="showKey" preset="card" style="width:480px" :title="`设置 ${keyTarget?.name} 密钥`">
      <NTag size="small" :bordered="false" type="info">AES-256-GCM 加密落盘，主密钥存本地文件（仅本机可读）</NTag>
      <NInput v-model:value="keyValue" type="password" show-password-on="click" placeholder="sk-..." style="margin-top:12px" />
      <template #footer>
        <NSpace justify="end">
          <NButton @click="showKey = false">取消</NButton>
          <NButton type="primary" @click="saveKey">保存</NButton>
        </NSpace>
      </template>
    </NModal>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }
.muted { opacity: 0.7; font-size: 14px; }
.card-head { display: flex; align-items: center; justify-content: space-between; width: 100%; }
.name { font-weight: 600; }
.url { font-size: 12px; opacity: 0.7; }
.keys { margin-top: 12px; display: flex; gap: 8px; flex-wrap: wrap; }
:deep(.mono) { font-family: 'JetBrains Mono', Consolas, monospace; }
</style>
