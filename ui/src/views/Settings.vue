<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  NInput, NInputNumber, NSwitch, NButton, NTag, NIcon, NGrid, NGridItem, useMessage,
} from 'naive-ui'
import { DownloadOutline, CloudUploadOutline, CopyOutline } from '@vicons/ionicons5'
import { useSettingsStore } from '../stores'
import { isTauri, exportConfig, importConfig, restartGateway } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import PageHeader from '../components/PageHeader.vue'
import GlassCard from '../components/ui/GlassCard.vue'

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

// NInputNumber 清空后 v-model 会变 null，直传 Rust 命令会反序列化失败（invalid args）。
// 提交前兜底回默认值并写回表单，让 UI 同步显示回落结果。
const NUM_DEFAULTS = { port: 8787, health_check_interval_secs: 30, retry_max: 2, retry_base_ms: 500, log_retention_days: 14 } as const
function sanitized(): typeof form.value {
  const f = { ...form.value }
  for (const k of Object.keys(NUM_DEFAULTS) as (keyof typeof NUM_DEFAULTS)[]) {
    if (f[k] == null) f[k] = NUM_DEFAULTS[k]
  }
  form.value = f
  return f
}

// ===== 统一脏检查保存条：输入类改动汇聚到底部浮条一次提交 =====
// 后端 update_settings 只收整份 Settings，旧版「分组保存」的粒度本是假象；
// 开关类仍即时生效，不参与脏跟踪。
const INPUT_KEYS = ['listen_host', 'port', 'health_check_interval_secs', 'retry_max', 'retry_base_ms', 'log_retention_days'] as const
type InputKey = (typeof INPUT_KEYS)[number]
const dirtyKeys = computed<InputKey[]>(() => {
  const saved = store.data
  if (!saved) return []
  return INPUT_KEYS.filter((k) => form.value[k] !== saved[k])
})
// 地址 / 端口变更需重启网关监听才生效 → 主按钮变形为「保存并重启网关」
const needsRestart = computed(() => dirtyKeys.value.includes('listen_host') || dirtyKeys.value.includes('port'))

const saveAll = guard(() => store.update(sanitized()), { success: '设置已保存', error: '保存失败' })
function resetForm() {
  if (store.data) form.value = { ...store.data }
}

// 即时生效的开关：写入对应字段并整份保存；失败回滚开关，避免 UI 显示与 DB 状态脱节。
// 整份提交会把未保存的输入改动一并带走（搭车保存），在成功文案中显式告知。
const toggler = (key: 'log_body' | 'key_cooldown_enabled' | 'log_to_file', text: (v: boolean) => string) =>
  guard(async (v: boolean) => {
    const prev = form.value[key]
    form.value[key] = v
    const rideAlong = dirtyKeys.value.length > 0
    try {
      await store.update(sanitized())
      return { v, rideAlong }
    } catch (e) {
      form.value[key] = prev
      throw e
    }
  }, { success: (r) => text(r.v) + (r.rideAlong ? '，其余改动已一并保存' : ''), error: '保存失败' })
const toggleLogBody = toggler('log_body', (v) => (v ? '已开启请求正文记录' : '已关闭请求正文记录'))
const toggleCooldown = toggler('key_cooldown_enabled', (v) => (v ? '已开启密钥冷却' : '已关闭密钥冷却'))
const toggleLogFile = toggler('log_to_file', (v) => `已${v ? '开启' : '关闭'}文件日志（重启应用后生效）`)

// 网络卡「重启网关」与保存条「保存并重启网关」共用的动作：
// 先整份持久化，再让网关按 DB 最新值重启监听。
// 非网络字段的未保存改动会被一并带走（搭车保存），在成功文案中显式告知。
const applyNetwork = guard(async () => {
  const rideAlong = dirtyKeys.value.some((k) => k !== 'listen_host' && k !== 'port')
  await store.update(sanitized()) // 先持久化（含地址/端口）
  const addr = await restartGateway() // 再让网关按 DB 最新值重启监听
  return { addr, rideAlong }
}, { busy: applying, success: (r) => `已生效，网关监听 ${r.addr}${r.rideAlong ? '，其余更改已一并保存' : ''}`, error: '应用失败' })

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
async function copyAddr(kind: 'openai' | 'anthropic') {
  const base = `http://${form.value.listen_host}:${form.value.port}`
  try {
    await navigator.clipboard.writeText(kind === 'openai' ? `${base}/v1` : base)
    message.success('网关地址已复制')
  } catch {
    message.error('复制失败，请手动选择复制')
  }
}
</script>

<template>
  <div class="w-full">
    <PageHeader title="系统设置" description="接入地址、网络与日志">
      <template #actions>
        <NButton size="small" @click="doExport">
          <template #icon><NIcon><DownloadOutline /></NIcon></template>导出配置
        </NButton>
        <NButton size="small" @click="fileInput?.click()">
          <template #icon><NIcon><CloudUploadOutline /></NIcon></template>导入配置
        </NButton>
        <input ref="fileInput" type="file" accept="application/json" style="display: none" @change="onImportFile" />
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览模式（改动不会持久化）</NTag>
      </template>
    </PageHeader>

    <div class="set-col">
      <!-- 宽屏满宽网格（≥1024 两列）：协议接入双卡 → 网络通栏（地址/端口与上方接入地址实时联动）
           → 可靠性 + 日志 双卡（均 3 行，fill 同行等高）；<1024 整体单列堆叠。
           协议卡整卡点击（或聚焦后 Enter / Space）复制接入地址；
           行首品牌色章复用 global.css 的 --brand-openai/--brand-anthropic 令牌 -->
      <NGrid cols="1 m:2" responsive="screen" :x-gap="12" :y-gap="12">
        <NGridItem>
          <GlassCard
            interactive
            fill
            role="button"
            tabindex="0"
            @click="copyAddr('openai')"
            @keydown.enter.prevent="copyAddr('openai')"
            @keydown.space.prevent="copyAddr('openai')"
          >
            <div class="proto-line">
              <span class="chip openai">OA</span>
              <div class="min-w-0 flex-1">
                <div class="text-[13px] font-semibold text-strong">
                  OpenAI 协议<span class="ml-1.5 text-xs font-normal text-faint">/v1/chat/completions 等</span>
                </div>
                <div class="mono mt-[3px] truncate text-[15px] font-semibold text-strong">
                  http://{{ form.listen_host }}:{{ form.port }}/v1
                </div>
              </div>
              <NButton size="tiny" quaternary class="copy-btn" @click.stop="copyAddr('openai')">
                <template #icon><NIcon :component="CopyOutline" /></template>复制
              </NButton>
            </div>
          </GlassCard>
        </NGridItem>
        <NGridItem>
          <GlassCard
            interactive
            fill
            role="button"
            tabindex="0"
            @click="copyAddr('anthropic')"
            @keydown.enter.prevent="copyAddr('anthropic')"
            @keydown.space.prevent="copyAddr('anthropic')"
          >
            <div class="proto-line">
              <span class="chip anthropic">AN</span>
              <div class="min-w-0 flex-1">
                <div class="text-[13px] font-semibold text-strong">
                  Anthropic 协议<span class="ml-1.5 text-xs font-normal text-faint">/v1/messages</span>
                </div>
                <div class="mono mt-[3px] truncate text-[15px] font-semibold text-strong">
                  http://{{ form.listen_host }}:{{ form.port }}
                </div>
              </div>
              <NButton size="tiny" quaternary class="copy-btn" @click.stop="copyAddr('anthropic')">
                <template #icon><NIcon :component="CopyOutline" /></template>复制
              </NButton>
            </div>
          </GlassCard>
        </NGridItem>

        <!-- 网络（通栏） -->
        <NGridItem span="1 m:2">
          <GlassCard title="网络" description="网关监听与状态探活" fill>
            <template #actions>
              <!-- 无脏改动时=纯重启监听；地址/端口脏时升级为主按钮，与保存条同义 -->
              <NButton size="small" :type="needsRestart ? 'primary' : 'default'" :loading="applying" @click="applyNetwork">
                {{ needsRestart ? '保存并重启网关' : '重启网关' }}
              </NButton>
            </template>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">监听地址</div>
                <div class="set-desc">建议 127.0.0.1，避免暴露公网</div>
              </div>
              <NInput v-model:value="form.listen_host" class="set-ctrl" style="width: 200px" />
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">监听端口</div>
                <div class="set-desc">网关 HTTP 服务端口，修改后需重启网关生效</div>
              </div>
              <NInputNumber v-model:value="form.port" :min="1" :max="65535" class="set-ctrl" style="width: 150px" />
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">探活间隔</div>
                <div class="set-desc">头部状态灯探活网关的间隔，仅影响状态灯显示</div>
              </div>
              <NInputNumber v-model:value="form.health_check_interval_secs" :min="1" :max="3600" class="set-ctrl" style="width: 150px">
                <template #suffix>秒</template>
              </NInputNumber>
            </div>
          </GlassCard>
        </NGridItem>

        <!-- 可靠性 -->
        <NGridItem>
          <GlassCard title="可靠性" description="上游失败时的冷却与重试策略" fill>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">密钥冷却</div>
                <div class="set-desc">开启后上游失败（超时 / 5xx / 网络错）的密钥临时冷却并故障转移；关闭则不冷却，仅按候选顺序重试</div>
              </div>
              <NSwitch :value="form.key_cooldown_enabled" class="set-ctrl" @update:value="toggleCooldown" />
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">同候选重试</div>
                <div class="set-desc">5xx / 超时 / 网络错时在同一候选上重试的额外次数（0=不重试，直接故障转移）</div>
              </div>
              <NInputNumber v-model:value="form.retry_max" :min="0" :max="10" class="set-ctrl" style="width: 150px">
                <template #suffix>次</template>
              </NInputNumber>
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">退避基数</div>
                <div class="set-desc">指数退避基数，第 k 次重试等待 基数 × 2^(k-1)；429 走冷却不重试</div>
              </div>
              <NInputNumber v-model:value="form.retry_base_ms" :min="100" :max="10000" :step="100" class="set-ctrl" style="width: 150px">
                <template #suffix>ms</template>
              </NInputNumber>
            </div>
          </GlassCard>
        </NGridItem>

        <!-- 日志 -->
        <NGridItem>
          <GlassCard title="日志" description="请求与运行日志的记录策略" fill>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">写入文件日志</div>
                <div class="set-desc">开启后运行日志写入 logs/ai-gateway.log（默认关闭；重启应用后生效）</div>
              </div>
              <NSwitch :value="form.log_to_file" class="set-ctrl" @update:value="toggleLogFile" />
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">记录请求正文</div>
                <div class="set-desc">即时生效：请求失败时把原始请求体写入日志，便于排查</div>
              </div>
              <NSwitch :value="form.log_body" class="set-ctrl" @update:value="toggleLogBody" />
            </div>
            <div class="set-row">
              <div class="set-text">
                <div class="set-label">保留天数</div>
                <div class="set-desc">启动时自动清理超过该天数的请求日志</div>
              </div>
              <NInputNumber v-model:value="form.log_retention_days" :min="1" :max="365" class="set-ctrl" style="width: 150px">
                <template #suffix>天</template>
              </NInputNumber>
            </div>
          </GlassCard>
        </NGridItem>
      </NGrid>

      <!-- 统一保存条：sticky 底部居中浮动胶囊；地址/端口脏时主按钮变形为「保存并重启网关」 -->
      <Transition name="savebar">
        <div v-if="dirtyKeys.length" class="savebar-wrap">
          <div class="savebar">
            <span class="savebar-dot" />
            <span class="savebar-text">有 {{ dirtyKeys.length }} 项未保存的更改</span>
            <span v-if="needsRestart" class="savebar-hint">地址 / 端口变更需重启网关生效</span>
            <NButton size="small" quaternary @click="resetForm">重置</NButton>
            <NButton v-if="needsRestart" size="small" type="primary" :loading="applying" @click="applyNetwork">
              保存并重启网关
            </NButton>
            <NButton v-else size="small" type="primary" @click="saveAll">保存更改</NButton>
          </div>
        </div>
      </Transition>
    </div>
  </div>
</template>

<style scoped>
/* 满宽网格列；底部留白兜底，保存条 sticky 时不遮末行 */
.set-col {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-bottom: 56px;
}

/* ===== 协议接入 hero ===== */
.proto-line {
  display: flex;
  align-items: center;
  gap: 12px;
}
.chip {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 36px;
  height: 36px;
  border-radius: var(--radius-control);
  font-family: 'JetBrains Mono', Consolas, monospace;
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.02em;
}
.chip.openai {
  color: var(--brand-openai);
  background: var(--brand-openai-bg);
}
.chip.anthropic {
  color: var(--brand-anthropic);
  background: var(--brand-anthropic-bg);
}
.copy-btn {
  opacity: 0.55;
  transition: opacity 0.15s ease;
}
.proto-line:hover .copy-btn,
.copy-btn:focus-visible {
  opacity: 1;
}

/* ===== 设置行范式：左文案（label + desc）右控件，行间 hairline 分隔 ===== */
.set-row {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 11px 0;
}
.set-row + .set-row {
  border-top: 1px solid var(--border-hairline);
}
.set-text {
  min-width: 0;
  flex: 1 1 auto;
}
.set-label {
  font-size: 13px;
  color: var(--text-default);
}
.set-desc {
  margin-top: 2px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-faint);
}
.set-ctrl {
  flex: none;
}
/* 窄窗：行退化为纵向堆叠，控件换行右对齐 */
@media (max-width: 640px) {
  .set-row {
    flex-wrap: wrap;
    row-gap: 8px;
  }
  .set-text {
    flex: 1 1 100%;
  }
  .set-ctrl {
    margin-left: auto;
  }
}

/* ===== 统一保存条 ===== */
.savebar-wrap {
  position: sticky;
  bottom: 16px;
  z-index: 10;
  display: flex;
  justify-content: center;
  /* 整行不拦截指针，仅胶囊本身可点，避免遮住下方卡片内容 */
  pointer-events: none;
}
.savebar {
  pointer-events: auto;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px 8px 14px;
  border-radius: var(--radius-pill);
  background: var(--glass-bg-strong);
  -webkit-backdrop-filter: blur(22px) saturate(1.5);
  backdrop-filter: blur(22px) saturate(1.5);
  border: 1px solid var(--glass-border);
  box-shadow: var(--glass-highlight), var(--shadow-popover);
}
.savebar-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--warning);
  flex: none;
}
.savebar-text {
  font-size: 12.5px;
  color: var(--text-default);
  white-space: nowrap;
}
.savebar-hint {
  font-size: 11.5px;
  color: var(--text-faint);
  white-space: nowrap;
}
@media (max-width: 640px) {
  .savebar-hint {
    display: none;
  }
  .savebar-text {
    white-space: normal;
  }
}
.savebar-enter-active,
.savebar-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}
.savebar-enter-from,
.savebar-leave-to {
  opacity: 0;
  transform: translateY(8px);
}
</style>
