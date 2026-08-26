<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  NButton, NIcon, NSwitch, NSpin, NEmpty,
  NInput, NSelect, NInputNumber, NFormItem, NPopconfirm, NTag,
} from 'naive-ui'
import { AddOutline, KeyOutline, RefreshOutline, CreateOutline, TrashOutline } from '@vicons/ionicons5'
import { useProvidersStore, useEnvironmentsStore } from '../stores'
import { isTauri, type Provider } from '../api'
import { useCountdown } from '../composables/useNow'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import { brandColor } from '../utils/brand'
import PageHeader from '../components/PageHeader.vue'
import KeyPoolBar from '../components/KeyPoolBar.vue'
import FormModal from '../components/FormModal.vue'
import ProviderKeysModal from '../components/ProviderKeysModal.vue'
import { protocolFormOptions } from '../utils/platforms'

const store = useProvidersStore()
const environments = useEnvironmentsStore()
const { guard } = useGuardedAction()
const cd = useCountdown() // 冷却倒计时：随全局秒级 tick 自刷新

const loadPage = guard(() => Promise.all([store.load(), environments.load()]), { error: '加载失败' })
onMounted(loadPage)

const protoOptions = protocolFormOptions
const environmentOptions = computed(() => environments.list.map((f) => ({ label: f.name, value: f.id })))

// ===== 页头汇总与状态筛选 =====
const totalKeys = computed(() => store.list.reduce((n, p) => n + p.active_keys + p.cooldown_keys + p.disabled_keys, 0))
const activeKeys = computed(() => store.list.reduce((n, p) => n + p.active_keys, 0))
const coolingKeys = computed(() => store.list.reduce((n, p) => n + p.cooldown_keys, 0))
const disabledCount = computed(() => store.list.filter((p) => !p.enabled).length)

type ProvFilter = 'cooldown' | 'disabled' | null
const filter = ref<ProvFilter>(null)
function toggleFilter(v: ProvFilter) {
  filter.value = filter.value === v ? null : v
}
const filtered = computed(() => {
  if (filter.value === 'cooldown') return store.list.filter((p) => p.cooldown_keys > 0)
  if (filter.value === 'disabled') return store.list.filter((p) => !p.enabled)
  return store.list
})

// 过半可用密钥进入冷却 → 警示条（少量冷却不打扰，仍显示「全部正常」）
const poolWarn = (p: Provider) => p.cooldown_keys > 0 && p.cooldown_keys >= p.active_keys

// 卡头 logo：名称首字符 + 品牌色（已知品牌命中色板，其余按名称哈希算法配色）
function logoStyle(name: string) {
  const c = brandColor(name)
  return { background: `color-mix(in srgb, ${c} 14%, transparent)`, color: c }
}

// ===== 添加 / 编辑供应商 =====
interface ProviderForm { id: string; name: string; protocol: string; base_url: string; weight: number; timeout_ms: number; environment_id: string | null }
const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<Provider, ProviderForm>({
  blank: () => ({ id: '', name: '', protocol: 'openai', base_url: '', weight: 1, timeout_ms: 0, environment_id: null }),
  fill: (p) => ({ id: p.id, name: p.name, protocol: p.protocol, base_url: p.base_url, weight: p.weight, timeout_ms: p.timeout_ms, environment_id: p.environment_id }),
  validate: (f) => (!f.name.trim() || !f.base_url.trim() ? '请填写名称与 BaseURL' : null),
  create: (f) => store.create(f.name.trim(), f.protocol, f.base_url.trim(), f.environment_id),
  // weight/timeout_ms 的 NInputNumber 清空后为 null：?? 兜底，避免 null 直传 Rust 命令
  update: (id, f) => store.update(id, f.name.trim(), f.protocol, f.base_url.trim(), f.weight ?? 1, f.timeout_ms ?? 0, f.environment_id),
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

// ===== 密钥管理（弹窗组件 ProviderKeysModal；changed 时刷新列表的密钥池计数）=====
const showKey = ref(false)
const keyTarget = ref<{ id: string; name: string } | null>(null)
function openKey(p: Provider) {
  keyTarget.value = { id: p.id, name: p.name }
  showKey.value = true
}
const onKeysChanged = guard(() => store.load())
</script>

<template>
  <div class="w-full">
    <PageHeader
      title="供应商"
      :description="`${store.list.length} 个上游 · ${totalKeys} 把密钥 · ${activeKeys} 可用 · ${coolingKeys} 冷却`"
    >
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
        <NButton type="primary" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>添加供应商
        </NButton>
      </template>
    </PageHeader>

    <!-- 状态摘要条：点击筛选（再点取消），与订阅用量页平台条同交互 -->
    <div class="plat-strip">
      <button class="plat" :class="{ on: filter === null }" @click="filter = null">
        <b>全部</b> · {{ store.list.length }}
      </button>
      <button
        class="plat"
        :class="{ on: filter === 'cooldown' }"
        :title="filter === 'cooldown' ? '取消筛选' : '只看有冷却密钥的供应商'"
        @click="toggleFilter('cooldown')"
      >
        <i v-if="coolingKeys" class="pdot" style="background: var(--warning)" /><b>冷却中</b> · {{ coolingKeys }} 把
      </button>
      <button
        class="plat"
        :class="{ on: filter === 'disabled' }"
        :title="filter === 'disabled' ? '取消筛选' : '只看已停用'"
        @click="toggleFilter('disabled')"
      >
        <b>已停用</b> · {{ disabledCount }}
      </button>
      <span class="plat-hint">密钥 AES-GCM 加密仅存本机 · 卡片右上角直达密钥管理</span>
    </div>

    <div v-if="store.loading && !store.list.length" class="flex justify-center py-[90px]"><NSpin /></div>
    <NEmpty
      v-else-if="!filtered.length"
      :description="store.list.length ? '没有匹配的供应商' : '尚未配置供应商'"
      class="mt-[60px]"
    />

    <div v-else class="pv-grid">
      <div v-for="p in filtered" :key="p.id" class="app-card app-card--hover pv-card" :class="{ dim: !p.enabled }">
        <!-- 卡头：logo + 名称/URL + 协议与环境 chip + 开关与工具钮 -->
        <div class="ac-head pv-head">
          <span class="pv-logo" :style="logoStyle(p.name)">{{ p.name.charAt(0).toUpperCase() }}</span>
          <div class="pv-namecol">
            <div class="pv-nameline">
              <span class="pv-name">{{ p.name }}</span>
              <span class="mini-chip" :class="`chip-${p.protocol}`">{{ p.protocol }}</span>
              <span v-if="p.environment_name" class="mini-chip chip-env" title="出站请求头环境">环境 · {{ p.environment_name }}</span>
            </div>
            <span class="pv-url mono">{{ p.base_url }}</span>
          </div>
          <span class="hd-right">
            <NSwitch :value="p.enabled" size="small" @update:value="(v) => setEnabled(p.id, v)" />
            <span class="ac-tools">
              <button v-if="p.cooldown_keys" class="tool danger" title="重置冷却密钥" @click="reactivate(p)">
                <NIcon :component="RefreshOutline" :size="15" />
              </button>
              <button class="tool" title="设置密钥" @click="openKey(p)">
                <NIcon :component="KeyOutline" :size="15" />
              </button>
              <button class="tool" title="编辑" @click="openEdit(p)">
                <NIcon :component="CreateOutline" :size="15" />
              </button>
              <NPopconfirm @positive-click="remove(p.id)">
                <template #trigger>
                  <button class="tool danger" title="删除">
                    <NIcon :component="TrashOutline" :size="15" />
                  </button>
                </template>
                确认删除该供应商及其密钥？
              </NPopconfirm>
            </span>
          </span>
        </div>

        <!-- 状态条：固定高槽位，卡片等高不跳动 -->
        <div class="pv-msg">
          <div v-if="!p.enabled" class="msgbar msgbar-off"><i class="cdot" />已停用 · 不参与调度</div>
          <div v-else-if="poolWarn(p)" class="msgbar msgbar-warn">
            <i class="cdot" />过半密钥进入冷却<template v-if="cd(p.cooldown_until) > 0">（剩余 {{ cd(p.cooldown_until) }}s）</template>，建议重置或补充密钥
          </div>
          <div v-else class="msgbar msgbar-ok"><i class="cdot" />全部正常</div>
        </div>

        <!-- 密钥池：构成条 + 计数 + 权重/超时 -->
        <div class="pv-pool">
          <KeyPoolBar :active="p.active_keys" :cooldown="p.cooldown_keys" :disabled="p.disabled_keys" :height="9" />
          <div class="pv-counts mono">
            <span><i class="cdot dot-ok" />可用 {{ p.active_keys }}</span>
            <span><i class="cdot dot-warn" />冷却 {{ p.cooldown_keys }}<template v-if="cd(p.cooldown_until) > 0"> · {{ cd(p.cooldown_until) }}s</template></span>
            <span><i class="cdot dot-off" />禁用 {{ p.disabled_keys }}</span>
            <span class="pv-meta">权重 {{ p.weight }} · {{ p.timeout_ms > 0 ? Math.round(p.timeout_ms / 1000) + 's 超时' : '不限超时' }}</span>
          </div>
        </div>
      </div>
    </div>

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
            <NButton size="tiny" quaternary class="ml-2" @click="noTimeout = false">设限</NButton>
          </template>
          <template v-else>
            <NInputNumber v-model:value="form.timeout_ms" :min="1000" :step="1000" />
            <span class="ml-1.5 text-xs text-muted">ms</span>
            <NButton size="tiny" quaternary class="ml-2" @click="noTimeout = true">不限</NButton>
          </template>
        </NFormItem>
      </template>
    </FormModal>

    <!-- 密钥管理 -->
    <ProviderKeysModal v-model:show="showKey" :provider="keyTarget" @changed="onKeysChanged" />
  </div>
</template>

<style scoped>
/* ==================== 供应商卡片（原型 docs/ui-prototype.html 同款） ==================== */
.pv-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.pv-card.dim {
  opacity: 0.55;
}
/* 卡头内容多（logo + 双行名称 + chips + 工具钮），窄屏允许折行 */
.pv-head {
  flex-wrap: wrap;
  row-gap: 8px;
}
.pv-logo {
  width: 34px;
  height: 34px;
  border-radius: 10px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 15px;
  font-weight: 800;
}
.pv-namecol {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
/* 名称行：协议/环境 chip 紧跟名称文字，不再垂直居中悬在双行列右侧 */
.pv-nameline {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.pv-nameline .pv-name {
  min-width: 0;
}
.pv-name {
  font-size: 14.5px;
  font-weight: 700;
  color: var(--text-strong);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pv-url {
  font-size: 11px;
  color: var(--text-faint);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* 状态槽位固定高度：无论有无告警都占据同样空间，保证同行卡片等高不跳动 */
.pv-msg {
  height: 33px;
}
.pv-pool {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: auto;
}
.pv-counts {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
  font-size: 11.5px;
  color: var(--text-muted);
}
.pv-counts > span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.pv-meta {
  margin-left: auto;
  color: var(--text-faint);
  font-size: 11px;
  white-space: nowrap;
}
.dot-ok {
  background: var(--success);
}
.dot-warn {
  background: var(--warning);
}
.dot-off {
  background: var(--text-faint);
  opacity: 0.6;
}
@media (max-width: 900px) {
  .pv-grid {
    grid-template-columns: 1fr;
  }
}
</style>
