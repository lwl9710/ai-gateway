<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { NCard, NButton, NIcon, NSpace, NSwitch, NTag, NModal, NInput, NAlert, NPopconfirm, useMessage } from 'naive-ui'
import { AddOutline, KeyOutline, CopyOutline, CheckmarkCircleOutline, TrashOutline } from '@vicons/ionicons5'
import { useGatewayKeysStore } from '../stores'
import { formatNumber, formatUsd, formatTime } from '../utils/format'
import { isTauri } from '../api'

const store = useGatewayKeysStore()
const message = useMessage()
onMounted(() => store.load())

const showCreate = ref(false)
const newName = ref('')
const createdKey = ref<string | null>(null)

function openCreate() {
  newName.value = ''
  createdKey.value = null
  showCreate.value = true
}
async function doCreate() {
  if (!newName.value.trim()) {
    message.warning('请输入名称')
    return
  }
  try {
    createdKey.value = await store.create(newName.value.trim())
    message.success('已创建')
  } catch (e) {
    message.error('创建失败：' + String(e))
  }
}
function copy(text: string) {
  navigator.clipboard?.writeText(text)
  message.success('已复制')
}
async function remove(id: string) {
  try {
    await store.remove(id)
    message.success('已删除')
  } catch (e) {
    message.error('删除失败：' + String(e))
  }
}
</script>

<template>
  <div class="page">
    <div class="head">
      <NSpace align="center">
        <NIcon :component="KeyOutline" size="20" />
        <span class="muted">客户端用 gw- 密钥调用网关</span>
        <NTag v-if="!isTauri" size="tiny" :bordered="false" type="warning">独立预览</NTag>
      </NSpace>
      <NButton type="primary" @click="openCreate">
        <template #icon><NIcon :component="AddOutline" /></template>新建密钥
      </NButton>
    </div>

    <NCard :bordered="false">
      <div class="tbl">
        <div class="th">
          <span>名称</span><span>前缀</span><span>启用</span><span>请求数</span><span>Token</span><span>费用</span><span>创建</span><span></span>
        </div>
        <div v-for="k in store.list" :key="k.id" class="tr" :class="{ off: !k.enabled }">
          <span class="name">{{ k.name }}</span>
          <span class="mono">{{ k.prefix }}***</span>
          <span><NSwitch :value="k.enabled" size="small" @update:value="(v) => store.setEnabled(k.id, v)" /></span>
          <span class="muted">{{ formatNumber(k.requests) }}</span>
          <span class="muted">{{ formatNumber(k.tokens) }}</span>
          <span>{{ formatUsd(k.cost_usd) }}</span>
          <span class="muted">{{ formatTime(k.created_at) }}</span>
          <span>
            <NPopconfirm @positive-click="remove(k.id)">
              <template #trigger>
                <NButton size="tiny" quaternary circle type="error">
                  <template #icon><NIcon :component="TrashOutline" /></template>
                </NButton>
              </template>
              删除该网关密钥？此操作不可撤销。
            </NPopconfirm>
          </span>
        </div>
      </div>
    </NCard>

    <NModal v-model:show="showCreate" preset="card" style="width:480px" title="新建网关密钥">
      <div v-if="!createdKey">
        <NInput v-model:value="newName" placeholder="名称（如：个人主力）" />
        <NAlert type="info" :bordered="false" style="margin-top:12px">完整密钥仅展示一次，请妥善保存。</NAlert>
      </div>
      <div v-else class="created">
        <NIcon :component="CheckmarkCircleOutline" size="40" color="#73d13d" />
        <div class="ck mono">{{ createdKey }}</div>
        <NButton type="primary" block @click="copy(createdKey!)"><template #icon><NIcon :component="CopyOutline" /></template>复制</NButton>
      </div>
      <template #footer>
        <NSpace justify="end">
          <template v-if="!createdKey">
            <NButton @click="showCreate = false">取消</NButton>
            <NButton type="primary" @click="doCreate">生成</NButton>
          </template>
          <NButton v-else type="primary" @click="showCreate = false">我已保存</NButton>
        </NSpace>
      </template>
    </NModal>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }
.muted { opacity: 0.6; font-size: 13px; }
.name { font-weight: 600; }
.tbl { font-size: 13px; }
.th, .tr { display: grid; grid-template-columns: 1fr 1fr 0.6fr 0.9fr 1fr 0.8fr 1fr 0.4fr; align-items: center; gap: 10px; padding: 12px 6px; }
.th { opacity: 0.5; font-size: 12px; border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.2)); }
.tr { border-bottom: 1px solid var(--n-border-color, rgba(128,128,128,.08)); }
.tr.off { opacity: 0.45; }
.created { display: flex; flex-direction: column; align-items: center; gap: 14px; padding: 8px 0; }
.ck { font-size: 17px; font-weight: 600; padding: 12px; border-radius: 8px; background: rgba(115,209,61,.12); width: 100%; text-align: center; word-break: break-all; }
:deep(.mono) { font-family: 'JetBrains Mono', Consolas, monospace; }
</style>
