<script setup lang="ts">
// 供应商密钥管理弹窗（从 Providers 页抽出）：密钥列表 + 添加行，
// 增删改后 emit changed 由父级刷新供应商列表（密钥池计数随之更新）。
import { ref, watch } from 'vue'
import {
  NButton, NIcon, NModal, NInput, NPopconfirm, NSpace, NTag, useMessage,
} from 'naive-ui'
import { AddOutline, BanOutline, PowerOutline, TrashOutline } from '@vicons/ionicons5'
import type { ProviderKey } from '../api'
import { listProviderKeys, addProviderKey, deleteProviderKey, disableProviderKey, enableProviderKey } from '../api'
import { useCountdown } from '../composables/useNow'
import { useGuardedAction } from '../composables/useGuardedAction'
import StatusPill from './StatusPill.vue'

const props = defineProps<{
  show: boolean
  provider: { id: string; name: string } | null
}>()
const emit = defineEmits<{ 'update:show': [boolean]; changed: [] }>()

const message = useMessage()
const { guard } = useGuardedAction()
const cd = useCountdown() // 冷却倒计时：随全局秒级 tick 自刷新

const keyList = ref<ProviderKey[]>([])
const keyLoading = ref(false)
const newLabel = ref('')
const newKey = ref('')

const loadKeys = guard(async () => {
  keyList.value = await listProviderKeys(props.provider!.id)
}, { busy: keyLoading, error: '加载失败' })

// 打开时重置输入并加载密钥列表
watch(
  () => props.show,
  (v) => {
    if (v) {
      newLabel.value = ''
      newKey.value = ''
      keyList.value = []
      loadKeys()
    }
  },
)

async function reloadAfterKey() {
  await loadKeys()
  emit('changed')
}
const addKeyAction = guard(async () => {
  await addProviderKey(props.provider!.id, newLabel.value.trim(), newKey.value.trim())
  newLabel.value = ''
  newKey.value = ''
}, { success: '密钥已添加（加密入库）', error: '添加失败', after: reloadAfterKey })
function onAddKey() {
  if (!props.provider || !newKey.value.trim()) {
    message.warning('请输入密钥')
    return
  }
  addKeyAction()
}
const removeKey = guard((id: string) => deleteProviderKey(id), { success: '密钥已删除', after: reloadAfterKey })
const disableKey = guard((id: string) => disableProviderKey(id), { success: '密钥已禁用', after: reloadAfterKey })
const enableKey = guard((id: string) => enableProviderKey(id), { success: '密钥已启用', after: reloadAfterKey })
</script>

<template>
  <NModal
    :show="show"
    preset="card"
    style="width: 560px"
    :title="`${provider?.name} · 密钥管理`"
    @update:show="emit('update:show', $event)"
  >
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
        <NButton @click="emit('update:show', false)">关闭</NButton>
      </NSpace>
    </template>
  </NModal>
</template>

<style scoped>
.mono {
  font-family: 'JetBrains Mono', Consolas, monospace;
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
