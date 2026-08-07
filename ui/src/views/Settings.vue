<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { NCard, NForm, NFormItem, NInput, NInputNumber, NSwitch, NButton, NSpace, NTag, NAlert, useMessage } from 'naive-ui'
import { DownloadOutline, CloudUploadOutline } from '@vicons/ionicons5'
import { useSettingsStore } from '../stores'
import { isTauri, exportConfig, importConfig } from '../api'

const store = useSettingsStore()
const message = useMessage()
const form = ref({ listen_host: '127.0.0.1', port: 8787, log_body: false, log_retention_days: 14 })
const fileInput = ref<HTMLInputElement | null>(null)

onMounted(async () => {
  await store.load()
  if (store.data) form.value = { ...store.data }
})

async function save() {
  await store.update(form.value)
  message.success('设置已保存（端口变更需重启网关生效）')
}

async function toggleLogBody(v: boolean) {
  form.value.log_body = v
  await store.update(form.value)
  message.success(v ? '已开启请求正文记录' : '已关闭请求正文记录')
}

async function doExport() {
  const cfg = await exportConfig()
  const blob = new Blob([JSON.stringify(cfg, null, 2)], { type: 'application/json' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = 'ai-gateway-config.json'
  a.click()
  URL.revokeObjectURL(url)
  message.success('配置已导出（不含密钥）')
}

function onImportFile(ev: Event) {
  const file = (ev.target as HTMLInputElement).files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = async () => {
    try {
      await importConfig(String(reader.result))
      await store.load()
      if (store.data) form.value = { ...store.data }
      message.success('配置已导入（端口等重启生效）')
    } catch (e) {
      message.error('导入失败：' + String(e))
    }
  }
  reader.readAsText(file)
  ;(ev.target as HTMLInputElement).value = ''
}
</script>

<template>
  <div class="page">
    <NCard title="网络" :bordered="false">
      <NTag v-if="!isTauri" size="small" :bordered="false" type="warning" style="margin-bottom:12px">独立预览模式（改动不会持久化）</NTag>
      <NForm label-placement="left" label-width="120" :show-feedback="false">
        <NFormItem label="监听地址">
          <NInput v-model:value="form.listen_host" style="width:260px" />
          <span class="hint">建议 127.0.0.1，避免暴露公网</span>
        </NFormItem>
        <NFormItem label="监听端口" style="margin-top:14px">
          <NInputNumber v-model:value="form.port" :min="1" :max="65535" style="width:160px" />
        </NFormItem>
      </NForm>
    </NCard>

    <NCard title="日志" :bordered="false" style="margin-top:16px">
      <NForm label-placement="left" label-width="120" :show-feedback="false">
        <NFormItem label="记录请求正文">
          <NSwitch :value="form.log_body" @update:value="toggleLogBody" />
          <span class="hint">即时生效：请求失败时把原始请求体写入日志，便于排查</span>
        </NFormItem>
        <NFormItem label="保留天数" style="margin-top:14px">
          <NInputNumber v-model:value="form.log_retention_days" :min="1" :max="365"><template #suffix>天</template></NInputNumber>
          <span class="hint">启动时自动清理超过该天数的请求日志</span>
        </NFormItem>
      </NForm>
      <NSpace style="margin-top:18px">
        <NButton type="primary" @click="save">保存</NButton>
      </NSpace>
    </NCard>

    <NAlert type="info" :bordered="false" style="margin-top:16px">
      网关地址（客户端工具指向此处）：<span class="mono">{{ form.listen_host }}:{{ form.port }}</span>
    </NAlert>

    <NCard title="配置导入 / 导出" :bordered="false" style="margin-top:16px">
      <NSpace>
        <NButton @click="doExport"><template #icon><NIcon><DownloadOutline /></NIcon></template>导出配置（剥离密钥）</NButton>
        <NButton @click="fileInput?.click()">
          <template #icon><NIcon><CloudUploadOutline /></NIcon></template>导入配置
        </NButton>
        <input ref="fileInput" type="file" accept="application/json" style="display:none" @change="onImportFile" />
      </NSpace>
    </NCard>
  </div>
</template>

<style scoped>
.page { width: 100%; max-width: 760px; }
.hint { opacity: 0.5; font-size: 12px; margin-left: 12px; }
:deep(.mono) { font-family: 'JetBrains Mono', Consolas, monospace; }
</style>
