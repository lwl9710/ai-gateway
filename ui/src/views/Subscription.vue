<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  NButton, NIcon, NSwitch, NSelect, NTooltip,
  NInput, NTag, NPopconfirm, NEmpty, useMessage,
} from 'naive-ui'
import {
  AddOutline, RefreshOutline, CreateOutline, TrashOutline, StarOutline, Star,
} from '@vicons/ionicons5'
import { useSubscriptionAccountsStore } from '../stores'
import { isTauri, type SubscriptionAccount, type SubscriptionPlatform } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import PageHeader from '../components/PageHeader.vue'
import FormModal from '../components/FormModal.vue'
import UsageWindowRows from '../components/UsageWindowRows.vue'
import { SUBSCRIPTION_PLATFORMS, platformLabel } from '../utils/platforms'
import { hhmm } from '../utils/format'

const store = useSubscriptionAccountsStore()
const message = useMessage()
const { guard } = useGuardedAction()

const loadPage = guard(() => store.load(), { error: '加载失败' })
onMounted(loadPage)

// ===== 平台元信息（utils/platforms.ts 单点登记）=====
const platformOptions = SUBSCRIPTION_PLATFORMS.map(({ value, label }) => ({ label, value }))

// ===== 平台摘要条（替代原文字墙 intro）：计数 / 异常红点 / 未配置，点击筛选 =====
interface PlatformSummary {
  value: SubscriptionPlatform
  label: string
  count: number
  errCount: number
}
const platformSummaries = computed<PlatformSummary[]>(() =>
  SUBSCRIPTION_PLATFORMS.map(({ value, label }) => {
    const accs = store.list.filter((a) => a.platform === value)
    return {
      value,
      label,
      count: accs.length,
      errCount: accs.filter((a) => a.last_query_ok === false).length,
    }
  }),
)
function platSuffix(p: PlatformSummary): string {
  if (!p.count) return '未配置'
  return p.errCount ? `${p.errCount} 异常` : `${p.count} 账号`
}
// 再点一次已选平台取消筛选（回到全部）
const activePlatform = ref<SubscriptionPlatform | null>(null)
function togglePlatform(v: SubscriptionPlatform) {
  activePlatform.value = activePlatform.value === v ? null : v
}
const filteredAccounts = computed(() =>
  activePlatform.value ? store.list.filter((a) => a.platform === activePlatform.value) : store.list,
)
const errCount = computed(() => store.list.filter((a) => a.last_query_ok === false).length)

// ===== 查询用量（按账号独立 loading）=====
const querying = ref<Set<string>>(new Set())
async function doQuery(acc: SubscriptionAccount) {
  querying.value.add(acc.id)
  try {
    const res = await store.queryUsage(acc.id)
    if (res.success) message.success('已获取最新用量')
    else message.warning(res.reason || '查询失败')
  } catch (e) {
    message.error('查询失败：' + String(e))
  } finally {
    querying.value.delete(acc.id)
  }
}

const busyAll = ref(false)
async function queryAll() {
  busyAll.value = true
  try {
    let failed = 0
    for (const acc of store.list) {
      try {
        const res = await store.queryUsage(acc.id)
        if (!res.success) failed += 1
      } catch {
        failed += 1 // 单个失败不阻断批量
      }
    }
    // 按结果分级提示：全部弹成功会把"每个账号都失败"伪装成已刷新
    if (failed === 0) message.success('已批量刷新用量')
    else if (failed === store.list.length) message.error('全部账号查询失败，原因见各卡片')
    else message.warning(`${failed} 个账号查询失败，原因见各卡片`)
  } finally {
    busyAll.value = false
  }
}

// ===== 添加 / 编辑 =====
interface AccountForm {
  id: string
  platform: SubscriptionPlatform
  label: string
  workspace_id: string
  credential: string
  is_default: boolean
}
const WS_ID_RE = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/
// 提交时按平台组装 meta：opencode 带 workspace_id，其余平台无附加字段
function buildMeta(f: AccountForm): Record<string, string> {
  return f.platform === 'opencode' ? { workspace_id: f.workspace_id.trim() } : {}
}
// 各平台凭据名与获取提示（表单 label 与 placeholder 共用）
const CREDENTIAL_META: Record<SubscriptionPlatform, { name: string; hint: string }> = {
  opencode: { name: 'auth cookie', hint: '浏览器 F12 获取的 auth cookie 原始值' },
  kimi: { name: 'Bearer Token', hint: 'Kimi 平台获取的 Bearer Token' },
  volcengine: { name: '控制台 Cookie', hint: '登录火山方舟控制台后 F12 复制的整段 Cookie' },
}
const credentialLabel = computed(() => CREDENTIAL_META[form.value.platform].name)
const credentialPlaceholder = computed(() =>
  editing.value ? `留空表示不修改${credentialLabel.value}` : CREDENTIAL_META[form.value.platform].hint,
)
const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<SubscriptionAccount, AccountForm>({
  blank: () => ({
    id: '', platform: 'opencode', label: '', workspace_id: '', credential: '',
    is_default: store.list.length === 0,
  }),
  fill: (a) => ({
    id: a.id, platform: a.platform, label: a.label,
    workspace_id: a.meta.workspace_id ?? '', credential: '', is_default: a.is_default,
  }),
  validate: (f, editing) => {
    if (f.platform === 'opencode') {
      if (!f.workspace_id.trim() || !WS_ID_RE.test(f.workspace_id.trim())) {
        return 'workspace_id 格式非法：仅允许 1-64 位字母/数字/下划线/连字符，首位须为字母或数字'
      }
      if (!editing && !f.credential.trim()) return '请填写 auth cookie'
    } else if (!editing && !f.credential.trim()) {
      return `请填写${CREDENTIAL_META[f.platform].name}`
    }
    return null
  },
  // 凭据编辑时留空 = 保留原凭据（传 null）
  create: (f) => store.create(f.platform, f.label.trim(), f.credential.trim(), buildMeta(f), f.is_default),
  update: (id, f) => store.update(id, f.label.trim(), f.credential.trim() || null, buildMeta(f), f.is_default),
  successText: { create: '账号已添加', update: '账号已更新' },
})

const remove = guard((id: string) => store.remove(id), { success: '已删除' })
const setDefault = guard((a: SubscriptionAccount) => store.setDefault(a.id), {
  success: (_r, a) => `${a.label} 已设为默认`,
  error: '设默认失败',
})
</script>

<template>
  <div class="w-full">
    <PageHeader
      title="订阅用量"
      :description="errCount ? `${store.list.length} 个账号 · ${errCount} 个异常` : `${store.list.length} 个账号`"
    >
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
        <NButton :loading="busyAll" :disabled="!store.list.length" @click="queryAll">
          <template #icon><NIcon :component="RefreshOutline" /></template>查询全部
        </NButton>
        <NButton type="primary" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>添加账号
        </NButton>
      </template>
    </PageHeader>

    <!-- 平台摘要条：替代原文字墙 intro，点击平台筛选 -->
    <div class="plat-strip">
      <button
        v-for="p in platformSummaries"
        :key="p.value"
        class="plat"
        :class="{ on: activePlatform === p.value }"
        :title="activePlatform === p.value ? '取消筛选' : `只看 ${p.label}`"
        @click="togglePlatform(p.value)"
      >
        <i v-if="p.errCount" class="pdot" />
        <b>{{ p.label }}</b>
        <span>{{ platSuffix(p) }}</span>
      </button>
      <span class="plat-hint">凭据 AES-256-GCM 加密仅存本机 · 点击平台筛选</span>
    </div>

    <NEmpty v-if="!store.list.length" description="尚未配置任何订阅账号" class="mt-[60px]">
      <template #extra>
        <NButton type="primary" @click="openAdd"><template #icon><NIcon :component="AddOutline" /></template>添加第一个账号</NButton>
      </template>
    </NEmpty>

    <!-- 账号卡片网格 -->
    <div v-else class="acc-grid">
      <div v-for="a in filteredAccounts" :key="a.id" class="app-card app-card--hover acc-card">
        <!-- 卡头：平台 chip + 名称 + 默认星标 + 更新时间 + 工具钮 -->
        <div class="ac-head">
          <span class="mini-chip">{{ platformLabel(a.platform) }}</span>
          <span class="ac-name">{{ a.label }}</span>
          <button
            class="ac-star"
            :class="{ off: !a.is_default }"
            :title="a.is_default ? '默认账号' : '设为默认'"
            :disabled="a.is_default"
            @click="setDefault(a)"
          >
            <NIcon :component="a.is_default ? Star : StarOutline" :size="16" />
          </button>
          <span v-if="a.last_query_at" class="ac-upd mono">{{ hhmm(a.last_query_at) }} 更新</span>
          <span class="ac-tools">
            <button
              class="tool"
              :class="{ spin: querying.has(a.id) }"
              title="查询用量"
              :disabled="querying.has(a.id)"
              @click="doQuery(a)"
            >
              <NIcon :component="RefreshOutline" :size="15" />
            </button>
            <NTooltip>
              <template #trigger>
                <button class="tool" title="编辑" @click="openEdit(a)">
                  <NIcon :component="CreateOutline" :size="15" />
                </button>
              </template>
              编辑
            </NTooltip>
            <NPopconfirm @positive-click="remove(a.id)">
              <template #trigger>
                <button class="tool danger" title="删除">
                  <NIcon :component="TrashOutline" :size="15" />
                </button>
              </template>
              确认删除该账号？
            </NPopconfirm>
          </span>
        </div>

        <!-- 查询失败：错误条 + 旧快照降透明 -->
        <div v-if="a.last_query_ok === false && a.last_error" class="msgbar msgbar-err">
          <i class="cdot" />上次查询失败：{{ a.last_error }}
        </div>

        <!-- 用量窗口行（三档平铺）；无快照时空态引导 -->
        <template v-if="a.last_groups?.length">
          <div v-if="a.last_query_ok === false" class="stale-note">以下为上次成功快照</div>
          <UsageWindowRows
            :groups="a.last_groups"
            :updated-at="a.last_query_at"
            :dimmed="a.last_query_ok === false"
          />
        </template>
        <div v-else class="no-snap">尚未查询 · 点击右上 ⟳ 获取最新用量</div>
      </div>
    </div>

    <!-- 添加 / 编辑 -->
    <FormModal
      v-model:show="show"
      :title="editing ? '编辑账号' : '添加账号'"
      :saving="saving"
      :save-text="editing ? '保存' : '添加'"
      @save="save"
    >
      <div class="mb-3.5 flex flex-col gap-1.5">
        <label class="text-[13px] font-semibold text-strong">平台 <span class="text-error">*</span></label>
        <NSelect v-model:value="form.platform" :options="platformOptions" :disabled="!!editing" />
        <span v-if="editing" class="text-[11.5px] opacity-60">平台创建后不可变更（凭据语义不同）</span>
      </div>
      <div class="mb-3.5 flex flex-col gap-1.5">
        <label class="text-[13px] font-semibold text-strong">标签</label>
        <NInput v-model:value="form.label" placeholder="如 主账号 / 备用（可选）" />
      </div>
      <div v-if="form.platform === 'opencode'" class="mb-3.5 flex flex-col gap-1.5">
        <label class="text-[13px] font-semibold text-strong">workspace_id <span class="text-error">*</span></label>
        <NInput v-model:value="form.workspace_id" placeholder="如 wrk_main_2026" />
        <span class="text-[11.5px] opacity-60">URL 中 opencode.ai/workspace/<b>这里</b>/go 的部分，注册时给的 opaque id</span>
      </div>
      <div class="mb-3.5 flex flex-col gap-1.5">
        <label class="text-[13px] font-semibold text-strong">{{ credentialLabel }} <span v-if="!editing" class="text-error">*</span></label>
        <NInput
          v-model:value="form.credential"
          type="password"
          show-password-on="click"
          :placeholder="credentialPlaceholder"
        />
        <span class="text-[11.5px] opacity-60">AES-256-GCM 加密落盘，只存本机。编辑时留空即保留原凭据</span>
      </div>
      <div class="flex flex-col gap-1.5">
        <label class="text-[13px] font-semibold text-strong">设为默认</label>
        <div class="flex flex-wrap items-center gap-2.5">
          <NSwitch v-model:value="form.is_default" />
          <span class="text-[11.5px] opacity-60">每个平台各有一个默认账号（CC Switch 等工具查询时不传 ID 即查默认）</span>
        </div>
      </div>
    </FormModal>
  </div>
</template>

<style scoped>
/* ==================== 账号卡片 ==================== */
.acc-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.acc-card {
  gap: 10px;
}
.ac-name {
  font-size: 15px;
  font-weight: 700;
  color: var(--text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ac-star {
  border: none;
  background: transparent;
  padding: 0;
  color: var(--warning);
  display: inline-flex;
  flex: none;
  cursor: pointer;
}
.ac-star.off {
  color: var(--text-faint);
  opacity: 0.6;
}
.ac-star.off:hover {
  opacity: 1;
}
.ac-upd {
  font-size: 11px;
  color: var(--text-faint);
  white-space: nowrap;
  flex: none;
}
/* 旧快照标注与空快照提示（错误条用全局 msgbar） */
.stale-note {
  font-size: 11px;
  color: var(--text-faint);
}
.no-snap {
  border-top: 1px solid var(--border-hairline);
  padding-top: 12px;
  font-size: 11.5px;
  color: var(--text-faint);
}

@media (max-width: 900px) {
  .acc-grid {
    grid-template-columns: 1fr;
  }
}
</style>
