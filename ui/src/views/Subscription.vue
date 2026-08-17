<script setup lang="ts">
import { onMounted, ref } from 'vue'
import {
  NButton, NIcon, NGrid, NGridItem, NSwitch,
  NInput, NTag, NProgress, NAlert, NPopconfirm, NEmpty, useMessage,
} from 'naive-ui'
import {
  AddOutline, RefreshOutline, CreateOutline, TrashOutline, SearchOutline, StarOutline, Star,
} from '@vicons/ionicons5'
import { useOcAccountsStore } from '../stores'
import { isTauri, type OcAccount, type OcUsageGroup } from '../api'
import { useNow } from '../composables/useNow'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import PageHeader from '../components/PageHeader.vue'
import FormModal from '../components/FormModal.vue'
import { relativeFromSeconds, fmtSecondsZh } from '../utils/format'

const store = useOcAccountsStore()
const message = useMessage()
const { guard } = useGuardedAction()
// 全局秒级 tick：驱动「重置倒计时」每秒自刷新
const now = useNow()

const loadPage = guard(() => store.load(), { error: '加载失败' })
onMounted(loadPage)

// 本地按后端 fmt_reset 规则格式化，并基于账号上次查询时刻实时递减剩余。
function buildRemaining(acc: OcAccount, g: OcUsageGroup): string {
  if (g.reset_in_sec == null) return g.reset_text ?? '?'
  const baseTs = acc.last_query_at ?? now.value
  return fmtSecondsZh(g.reset_in_sec - (now.value - baseTs))
}

function percentColor(p: number): 'default' | 'success' | 'warning' | 'error' {
  if (p >= 90) return 'error'
  if (p >= 80) return 'warning'
  return p > 0 ? 'success' : 'default'
}
const groupLabel: Record<string, string> = { rolling: '滚动用量', weekly: '每周用量', monthly: '每月用量' }

// ===== 查询用量（按账号独立 loading）=====
const querying = ref<Set<string>>(new Set())
async function doQuery(acc: OcAccount) {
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
    for (const acc of store.list) {
      try {
        await store.queryUsage(acc.id)
      } catch {
        /* 单个失败不阻断批量 */
      }
    }
    message.success('已批量刷新用量')
  } finally {
    busyAll.value = false
  }
}

// ===== 添加 / 编辑 =====
interface AccountForm { id: string; label: string; workspace_id: string; auth_cookie: string; is_default: boolean }
const WS_ID_RE = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/
const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<OcAccount, AccountForm>({
  blank: () => ({ id: '', label: '', workspace_id: '', auth_cookie: '', is_default: store.list.length === 0 }),
  fill: (a) => ({ id: a.id, label: a.label, workspace_id: a.workspace_id, auth_cookie: '', is_default: a.is_default }),
  validate: (f, editing) => {
    if (!f.workspace_id.trim() || !WS_ID_RE.test(f.workspace_id.trim())) {
      return 'workspace_id 格式非法：仅允许 1-64 位字母/数字/下划线/连字符，首位须为字母或数字'
    }
    if (!editing && !f.auth_cookie.trim()) return '请填写 auth cookie'
    return null
  },
  // cookie 编辑时留空 = 保留原凭据（传 null）
  create: (f) => store.create(f.label.trim(), f.auth_cookie.trim(), f.workspace_id.trim(), f.is_default),
  update: (id, f) => store.update(id, f.label.trim(), f.auth_cookie.trim() || null, f.workspace_id.trim(), f.is_default),
  successText: { create: '账号已添加', update: '账号已更新' },
})

const remove = guard((id: string) => store.remove(id), { success: '已删除' })
const setDefault = guard((a: OcAccount) => store.setDefault(a.id), {
  success: (_r, a) => `${a.label} 已设为默认`,
  error: '设默认失败',
})
</script>

<template>
  <div class="page">
    <PageHeader title="订阅用量" :description="`OpenCode Go 账号与用量实时查询（共 ${store.list.length} 个）`">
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

    <div class="intro">
      抓取
      <span class="mono">opencode.ai/workspace/&lt;workspace_id&gt;/go</span>
      页面解析滚动 / 周 / 月三组用量。workspace_id 形如
      <span class="mono">wrk_xxx</span>，auth cookie 在浏览器开发者工具(F12)获取，加密入库仅存本机。
    </div>

    <NEmpty v-if="!store.list.length" description="尚未配置任何 OpenCode 账号" class="empty">
      <template #extra>
        <NButton type="primary" @click="openAdd"><template #icon><NIcon :component="AddOutline" /></template>添加第一个账号</NButton>
      </template>
    </NEmpty>

    <NGrid v-else cols="1 l:2" responsive="screen" :x-gap="12" :y-gap="12">
      <NGridItem v-for="a in store.list" :key="a.id">
        <div class="app-card scard">
          <div class="sc-head">
            <div class="sc-left">
              <span class="sc-label">{{ a.label }}</span>
              <NTag v-if="a.is_default" size="small" type="primary" :bordered="false">默认</NTag>
            </div>
            <NButton v-if="!a.is_default" size="tiny" quaternary title="设为默认" @click="setDefault(a)">
              <template #icon><NIcon :component="StarOutline" /></template>
            </NButton>
            <NTag v-else size="tiny" :bordered="false"><template #icon><NIcon :component="Star" /></template></NTag>
          </div>

          <div class="sc-meta">
            <span class="line"><span class="k">workspace</span><span class="v mono">{{ a.workspace_id }}</span></span>
            <span class="line"><span class="k">cookie</span><span class="v mono">{{ a.masked_cookie || '—' }}</span></span>
          </div>

          <!-- 上次查询状态 -->
          <div class="sc-status">
            <template v-if="a.last_query_ok === null">
              <span class="dot" />从未查询
            </template>
            <template v-else-if="a.last_query_ok">
              <span class="dot dot-ok" />成功 · {{ a.last_query_at ? relativeFromSeconds(a.last_query_at) : '' }}
            </template>
            <template v-else>
              <span class="dot dot-err" />失败 · {{ relativeFromSeconds(a.last_query_at ?? 0) }}
            </template>
          </div>

          <!-- 用量展示 -->
          <div v-if="a.last_groups && a.last_groups.length" class="usage">
            <div v-for="g in a.last_groups" :key="g.name" class="urow">
              <div class="urow-top">
                <span class="u-name">{{ groupLabel[g.name] || g.name }}</span>
                <span class="u-stat tag" :class="'stat-' + percentColor(g.percent)">{{ g.status || '—' }}</span>
              </div>
              <NProgress
                type="line"
                :percentage="g.percent"
                :color="percentColor(g.percent) === 'error' ? '#ef4444' : percentColor(g.percent) === 'warning' ? '#f59e0b' : '#22c55e'"
                :rail-color="undefined"
                :show-indicator="true"
                :height="10"
                :border-radius="6"
              />
              <div class="u-reset">重置倒计时 <span class="mono">{{ buildRemaining(a, g) }}</span></div>
            </div>
          </div>

          <!-- 失败原因 -->
          <NAlert v-if="a.last_query_ok === false && a.last_error" type="error" :show-icon="true" class="sc-alert">
            {{ a.last_error }}
          </NAlert>

          <div class="sc-foot">
            <NButton size="small" type="primary" :loading="querying.has(a.id)" @click="doQuery(a)">
              <template #icon><NIcon :component="SearchOutline" /></template>查询用量
            </NButton>
            <NButton size="small" tertiary @click="openEdit(a)">
              <template #icon><NIcon :component="CreateOutline" /></template>编辑
            </NButton>
            <NPopconfirm @positive-click="remove(a.id)">
              <template #trigger>
                <NButton size="small" tertiary type="error">
                  <template #icon><NIcon :component="TrashOutline" /></template>删除
                </NButton>
              </template>
              确认删除该账号？
            </NPopconfirm>
          </div>
        </div>
      </NGridItem>
    </NGrid>

    <!-- 添加 / 编辑 -->
    <FormModal
      v-model:show="show"
      :title="editing ? '编辑账号' : '添加账号'"
      :saving="saving"
      :save-text="editing ? '保存' : '添加'"
      @save="save"
    >
      <div class="fm-row">
        <label>标签</label>
        <NInput v-model:value="form.label" placeholder="如 主账号 / 备用（可选）" />
      </div>
      <div class="fm-row">
        <label>workspace_id <span class="req">*</span></label>
        <NInput v-model:value="form.workspace_id" placeholder="如 wrk_main_2026" />
        <span class="hint">URL 中 opencode.ai/workspace/<b>这里</b>/go 的部分，注册时给的 opaque id</span>
      </div>
      <div class="fm-row">
        <label>auth cookie <span v-if="!editing" class="req">*</span></label>
        <NInput
          v-model:value="form.auth_cookie"
          type="password"
          show-password-on="click"
          :placeholder="editing ? '留空表示不修改 cookie' : '浏览器 F12 获取的 auth cookie 原始值'"
        />
        <span class="hint">AES-256-GCM 加密落盘，只存本机。编辑时留空即保留原凭据</span>
      </div>
      <div class="fm-row last">
        <label>设为默认</label>
        <div class="fm-switch">
          <NSwitch v-model:value="form.is_default" />
          <span class="hint">默认账号标记用途（CC Switch 等工具查询时不传 ID 即查默认）</span>
        </div>
      </div>
    </FormModal>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.intro {
  font-size: 12.5px;
  color: var(--text-muted);
  background: var(--surface-1);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-card);
  padding: 12px 16px;
  margin-bottom: 18px;
  line-height: 1.7;
}
.empty {
  margin-top: 60px;
}
.scard { gap: 13px; }
.sc-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.sc-left { display: flex; align-items: center; gap: 8px; min-width: 0; }
.sc-label { font-size: 15px; font-weight: 700; color: var(--text-strong); }
.sc-meta { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.line { display: flex; gap: 8px; }
.line .k { color: var(--text-faint); min-width: 64px; }
.line .v { color: var(--text-muted); }
.sc-status { font-size: 12.5px; color: var(--text-muted); display: inline-flex; align-items: center; gap: 7px; }
.dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-faint); display: inline-block; }
.dot-ok { background: var(--success); }
.dot-err { background: var(--error); }
.usage { display: flex; flex-direction: column; gap: 14px; border-top: 1px dashed var(--border-hairline); padding-top: 12px; }
.urow { display: flex; flex-direction: column; gap: 5px; }
.urow-top { display: flex; align-items: center; justify-content: space-between; }
.u-name { font-size: 12.5px; color: var(--text-muted); }
.u-stat { font-size: 11px; padding: 1px 7px; border-radius: 6px; background: var(--surface-1); }
.stat-error { color: var(--error); }
.stat-warning { color: var(--warning); }
.stat-success { color: var(--success); }
.u-reset { font-size: 11.5px; color: var(--text-faint); }
.sc-alert { margin-top: 2px; }
.sc-foot { display: flex; justify-content: flex-end; gap: 8px; border-top: 1px solid var(--border-hairline); padding-top: 14px; }
.fm-row { display: flex; flex-direction: column; gap: 6px; margin-bottom: 14px; }
.fm-row.last { margin-bottom: 0; }
.fm-row label { font-size: 13px; font-weight: 600; color: var(--text-strong); }
/* 开关行：开关左对齐，提示跟随其后 */
.fm-switch { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.req { color: var(--error); }
.hint { font-size: 11.5px; opacity: 0.6; }
:deep(.n-progress .n-progress-graph-line-indicator) { transition: width 0.3s ease; }
</style>
