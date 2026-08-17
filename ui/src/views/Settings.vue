<script setup lang="ts">
import { onMounted, ref } from 'vue'
import {
  NForm, NFormItem, NInput, NInputNumber, NSwitch, NButton, NSpace, NTag, NIcon, NGrid, NGridItem, useMessage,
} from 'naive-ui'
import { DownloadOutline, CloudUploadOutline, CopyOutline } from '@vicons/ionicons5'
import { useSettingsStore } from '../stores'
import { isTauri, exportConfig, importConfig, restartGateway } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import PageHeader from '../components/PageHeader.vue'
import SectionCard from '../components/SectionCard.vue'

const store = useSettingsStore()
const message = useMessage()
const { guard } = useGuardedAction()
const form = ref({ listen_host: '127.0.0.1', port: 8787, log_body: false, log_retention_days: 14, key_cooldown_enabled: true, log_to_file: false, retry_max: 2, retry_base_ms: 500, health_check_interval_secs: 30 })
const fileInput = ref<HTMLInputElement | null>(null)
const applying = ref(false)

const loadPage = guard(async () => {
  await store.load()
  if (store.data) form.value = { ...store.data }
}, { error: '加载失败' })
onMounted(loadPage)

// 同一「保存整份设置」动作，仅成功文案不同
const saver = (success: string) => guard(() => store.update(form.value), { success, error: '保存失败' })
const save = saver('设置已保存')
const saveRetry = saver('重试退避设置已保存')
const saveHealth = saver('探活间隔已保存')

// 即时生效的开关：写入对应字段并整份保存
const toggler = (key: 'log_body' | 'key_cooldown_enabled' | 'log_to_file', text: (v: boolean) => string) =>
  guard(async (v: boolean) => {
    form.value[key] = v
    await store.update(form.value)
    return v
  }, { success: (v) => text(v), error: '保存失败' })
const toggleLogBody = toggler('log_body', (v) => (v ? '已开启请求正文记录' : '已关闭请求正文记录'))
const toggleCooldown = toggler('key_cooldown_enabled', (v) => (v ? '已开启密钥冷却' : '已关闭密钥冷却'))
const toggleLogFile = toggler('log_to_file', (v) => `已${v ? '开启' : '关闭'}文件日志（重启应用后生效）`)

const applyNetwork = guard(async () => {
  await store.update(form.value) // 先持久化（含地址/端口）
  return restartGateway() // 再让网关按 DB 最新值重启监听
}, { busy: applying, success: (addr) => `已生效，网关监听 ${addr}`, error: '应用失败' })

const doExport = guard(async () => {
  const cfg = await exportConfig()
  const blob = new Blob([JSON.stringify(cfg, null, 2)], { type: 'application/json' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = 'aigateway-config.json'
  a.click()
  URL.revokeObjectURL(url)
}, { success: '配置已导出（不含密钥）', error: '导出失败' })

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
function copyAddr(kind: 'openai' | 'anthropic') {
  const base = `http://${form.value.listen_host}:${form.value.port}`
  navigator.clipboard?.writeText(kind === 'openai' ? `${base}/v1` : base)
  message.success('网关地址已复制')
}
</script>

<template>
  <div class="page">
    <PageHeader title="系统设置" description="网络、日志与诊断">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览模式（改动不会持久化）</NTag>
      </template>
    </PageHeader>

    <!-- 网关地址速查（顶部全宽） -->
    <div class="gw-addr">
      <div class="ga-row" @click="copyAddr('openai')">
        <div class="ga-left">
          <span class="ga-label">OpenAI 协议</span>
          <span class="ga-addr mono">http://{{ form.listen_host }}:{{ form.port }}/v1</span>
        </div>
        <NButton size="small" quaternary @click.stop="copyAddr('openai')"><template #icon><NIcon :component="CopyOutline" /></template></NButton>
      </div>
      <div class="ga-row" @click="copyAddr('anthropic')">
        <div class="ga-left">
          <span class="ga-label">Anthropic 协议</span>
          <span class="ga-addr mono">http://{{ form.listen_host }}:{{ form.port }}</span>
        </div>
        <NButton size="small" quaternary @click.stop="copyAddr('anthropic')"><template #icon><NIcon :component="CopyOutline" /></template></NButton>
      </div>
    </div>

    <!-- 宽屏两列；窄屏自动回退单列 -->
    <NGrid cols="1 m:2" responsive="screen" :x-gap="12" :y-gap="12" class="mt">
      <!-- 网络 -->
      <NGridItem>
        <SectionCard title="网络" fill>
          <template #actions>
            <NButton size="small" @click="saveHealth">保存</NButton>
            <NButton size="small" type="primary" :loading="applying" @click="applyNetwork">重启</NButton>
          </template>
          <NForm label-placement="left" label-width="110" :show-feedback="false" class="set-form">
            <NFormItem label="监听地址">
              <NInput v-model:value="form.listen_host" class="input-host" />
              <span class="hint">建议 127.0.0.1，避免暴露公网</span>
            </NFormItem>
            <NFormItem label="监听端口">
              <NInputNumber v-model:value="form.port" :min="1" :max="65535" class="input-num" />
            </NFormItem>
            <NFormItem label="探活间隔">
              <NInputNumber v-model:value="form.health_check_interval_secs" :min="1" :max="3600" class="input-num"><template #suffix>秒</template></NInputNumber>
              <span class="hint">头部状态灯探活网关的间隔，仅影响状态灯显示</span>
            </NFormItem>
          </NForm>
        </SectionCard>
      </NGridItem>

      <!-- 密钥冷却 -->
      <NGridItem>
        <SectionCard title="密钥冷却" fill>
          <NForm label-placement="left" label-width="110" :show-feedback="false">
            <NFormItem label="启用冷却">
              <NSwitch :value="form.key_cooldown_enabled" @update:value="toggleCooldown" />
              <span class="hint">开启后上游失败（超时 / 5xx / 网络错）的密钥临时冷却并故障转移；关闭则不冷却，仅按候选顺序重试</span>
            </NFormItem>
          </NForm>
        </SectionCard>
      </NGridItem>

      <!-- 重试退避 -->
      <NGridItem>
        <SectionCard title="重试退避" fill>
          <template #actions>
            <NButton size="small" type="primary" @click="saveRetry">保存</NButton>
          </template>
          <NForm label-placement="left" label-width="110" :show-feedback="false" class="set-form">
            <NFormItem label="同候选重试">
              <NInputNumber v-model:value="form.retry_max" :min="0" :max="10" class="input-num"><template #suffix>次</template></NInputNumber>
              <span class="hint">5xx / 超时 / 网络错时在同一候选上重试的额外次数（0=不重试，直接故障转移）</span>
            </NFormItem>
            <NFormItem label="退避基数">
              <NInputNumber v-model:value="form.retry_base_ms" :min="100" :max="10000" :step="100" class="input-num"><template #suffix>ms</template></NInputNumber>
              <span class="hint">指数退避基数，第 k 次重试等待 基数 × 2^(k-1)；429 走冷却不重试</span>
            </NFormItem>
          </NForm>
        </SectionCard>
      </NGridItem>

      <!-- 日志 -->
      <NGridItem>
        <SectionCard title="日志" fill>
          <template #actions>
            <NButton size="small" type="primary" @click="save">保存</NButton>
          </template>
          <NForm label-placement="left" label-width="110" :show-feedback="false" class="set-form">
            <NFormItem label="写入文件日志">
              <NSwitch :value="form.log_to_file" @update:value="toggleLogFile" />
              <span class="hint">开启后运行日志写入 logs/ai-gateway.log（默认关闭；重启应用后生效）</span>
            </NFormItem>
            <NFormItem label="记录请求正文">
              <NSwitch :value="form.log_body" @update:value="toggleLogBody" />
              <span class="hint">即时生效：请求失败时把原始请求体写入日志，便于排查</span>
            </NFormItem>
            <NFormItem label="保留天数">
              <NInputNumber v-model:value="form.log_retention_days" :min="1" :max="365"><template #suffix>天</template></NInputNumber>
              <span class="hint">启动时自动清理超过该天数的请求日志</span>
            </NFormItem>
          </NForm>
        </SectionCard>
      </NGridItem>

      <!-- 配置导入 / 导出 -->
      <NGridItem>
        <SectionCard title="配置导入 / 导出" fill>
          <div class="hint export-hint">导出包含供应商、路由、设置与单价，但会剥离所有密钥。</div>
          <NSpace>
            <NButton @click="doExport"><template #icon><NIcon><DownloadOutline /></NIcon></template>导出配置</NButton>
            <NButton @click="fileInput?.click()">
              <template #icon><NIcon><CloudUploadOutline /></NIcon></template>导入配置
            </NButton>
            <input ref="fileInput" type="file" accept="application/json" style="display: none" @change="onImportFile" />
          </NSpace>
        </SectionCard>
      </NGridItem>
    </NGrid>
  </div>
</template>

<style scoped>
.page {
  width: 100%;
}
.gw-addr {
  padding: 6px 18px;
  border-radius: var(--radius-card);
  background: var(--accent-tint);
  border: 1px solid var(--accent-tint-strong);
}
.ga-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  margin: 0 -10px;
  border-radius: var(--radius-control);
  cursor: pointer;
  transition: background 0.15s ease;
}
.ga-row:hover {
  background: var(--accent-tint-strong);
}
.ga-left {
  display: flex;
  align-items: baseline;
  gap: 12px;
  min-width: 0;
}
.ga-label {
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
  min-width: 96px;
}
.ga-addr {
  font-size: 15px;
  font-weight: 700;
  color: var(--accent);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mt {
  margin-top: 12px;
}
.set-form :deep(.n-form-item + .n-form-item) {
  margin-top: 14px;
}
.input-host {
  width: 240px;
}
.input-num {
  width: 150px;
}
.export-hint {
  margin-bottom: 12px;
}
.hint {
  opacity: 0.55;
  font-size: 12px;
  margin-left: 12px;
}
:deep(.muted) {
  color: var(--text-muted);
}
.lf-total {
  font-size: 12px;
  color: var(--text-faint);
}
.lf-dir {
  font-size: 13px;
  color: var(--text-muted);
  word-break: break-all;
}
:deep(.mono) {
  font-family: 'JetBrains Mono', Consolas, monospace;
}
</style>
