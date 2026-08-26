<script setup lang="ts">
import { onMounted } from 'vue'
import {
  NButton, NIcon, NGrid, NGridItem, NSpin, NInput, NFormItem, NPopconfirm, NTag, useMessage,
} from 'naive-ui'
import { AddOutline, CreateOutline, TrashOutline, CopyOutline, CloseOutline } from '@vicons/ionicons5'
import { useEnvironmentsStore } from '../stores'
import { isTauri, type Environment } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useEntityDialog } from '../composables/useEntityDialog'
import PageHeader from '../components/PageHeader.vue'
import FormModal from '../components/FormModal.vue'

const store = useEnvironmentsStore()
const message = useMessage()
const { guard } = useGuardedAction()

const loadPage = guard(() => store.load(), { error: '加载失败' })
onMounted(loadPage)

// ===== 头部校验（与后端 HOP_BY_HOP_HEADERS + content-type 保护保持一致）=====
const HEADER_TOKEN_RE = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/
const PROTECTED = [
  'content-type', 'content-length', 'host', 'connection', 'transfer-encoding', 'accept-encoding',
  'upgrade', 'te', 'trailer', 'keep-alive',
]

// 动态键值行用数组承载（Record 无法稳定排序/删除行），保存时还原为 Record
interface HeaderRow { key: string; value: string }
interface EnvironmentForm { id: string; name: string; rows: HeaderRow[] }

function rowsToHeaders(rows: HeaderRow[]): Record<string, string> {
  const out: Record<string, string> = {}
  for (const r of rows) {
    const k = r.key.trim()
    if (k && r.value !== '') out[k] = r.value
  }
  return out
}

const { show, editing, form, saving, openAdd, openEdit, save } = useEntityDialog<Environment, EnvironmentForm>({
  blank: () => ({ id: '', name: '', rows: [{ key: 'User-Agent', value: '' }] }),
  fill: (f) => ({ id: f.id, name: f.name, rows: Object.entries(f.headers).map(([key, value]) => ({ key, value })) }),
  validate: (f) => {
    if (!f.name.trim()) return '请填写环境名称'
    const rows = f.rows.filter((r) => r.key.trim() || r.value !== '')
    if (!rows.length) return '请至少添加一个请求头'
    const seen = new Set<string>()
    for (const r of rows) {
      if (!r.key.trim()) return '请求头名不能为空'
      if (!HEADER_TOKEN_RE.test(r.key.trim())) return `非法请求头名：${r.key}（仅允许 HTTP token 字符）`
      const lower = r.key.trim().toLowerCase()
      if (PROTECTED.includes(lower) || lower.startsWith('proxy-')) return `请求头 ${r.key} 受保护（影响 HTTP 传输，由网关自管），请移除`
      if (seen.has(lower)) return `请求头名重复：${r.key}`
      seen.add(lower)
    }
    return null
  },
  create: (f) => store.create(f.name.trim(), rowsToHeaders(f.rows)),
  update: (id, f) => store.update(id, f.name.trim(), rowsToHeaders(f.rows)),
  successText: { create: '环境已创建', update: '环境已更新' },
})

function addRow() {
  form.value.rows.push({ key: '', value: '' })
}
function removeRow(i: number) {
  form.value.rows.splice(i, 1)
}
// 克隆：以现有环境预填新建表单（纯前端，不产生后端调用）
function openClone(f: Environment) {
  openAdd()
  form.value.name = `${f.name} 副本`
  form.value.rows = Object.entries(f.headers).map(([key, value]) => ({ key, value }))
}

const remove = guard((id: string) => store.remove(id), { success: '已删除（引用它的供应商已自动解绑）' })
</script>

<template>
  <div class="w-full">
    <PageHeader title="环境管理" :description="`出站请求头环境（共 ${store.list.length} 个）`">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（模拟数据）</NTag>
        <NButton type="primary" @click="openAdd">
          <template #icon><NIcon :component="AddOutline" /></template>添加环境
        </NButton>
      </template>
    </PageHeader>

    <div v-if="store.loading && !store.list.length" class="flex justify-center py-[90px]"><NSpin /></div>
    <NGrid v-else cols="1 m:2" responsive="screen" :x-gap="12" :y-gap="12">
      <NGridItem v-for="f in store.list" :key="f.id">
        <div class="app-card app-card--hover app-card--fill">
          <div class="flex items-center justify-between gap-2.5">
            <span class="text-[15px] font-bold text-strong">{{ f.name }}</span>
            <NTag size="small" :bordered="false" :type="f.usage_count > 0 ? 'info' : 'default'">
              {{ f.usage_count > 0 ? `被 ${f.usage_count} 个供应商引用` : '未被引用' }}
            </NTag>
          </div>

          <!-- 上限 6 行（行高 18 + 间距 6 = 138px），超出卡内滚动，避免撑高同行卡片 -->
          <div class="max-h-[138px] flex flex-col gap-1.5 overflow-y-auto pr-1">
            <div v-for="(value, key) in f.headers" :key="key" class="mono flex min-w-0 gap-1.5 text-xs leading-normal">
              <span class="shrink-0 text-muted">{{ key }}:</span>
              <span class="truncate text-default" :title="value">{{ value }}</span>
            </div>
          </div>

          <div class="mt-auto flex justify-end gap-2 border-t border-line pt-3.5">
            <NButton size="small" tertiary @click="openClone(f)">
              <template #icon><NIcon :component="CopyOutline" /></template>克隆
            </NButton>
            <NButton size="small" tertiary @click="openEdit(f)">
              <template #icon><NIcon :component="CreateOutline" /></template>编辑
            </NButton>
            <NPopconfirm @positive-click="remove(f.id)">
              <template #trigger>
                <NButton size="small" tertiary type="error">
                  <template #icon><NIcon :component="TrashOutline" /></template>删除
                </NButton>
              </template>
              确认删除该环境？引用它的供应商将自动解绑。
            </NPopconfirm>
          </div>
        </div>
      </NGridItem>
    </NGrid>

    <!-- 添加 / 编辑 / 克隆 -->
    <FormModal
      v-model:show="show"
      :title="editing ? '编辑环境' : '添加环境'"
      width="560px"
      :saving="saving"
      :save-text="editing ? '保存' : '添加'"
      @save="save"
    >
      <NFormItem label="名称"><NInput v-model:value="form.name" placeholder="如 Claude Code CLI / Chrome 浏览器" /></NFormItem>
      <NFormItem label="请求头">
        <div class="flex w-full flex-col gap-2">
          <!-- 行多时仅滚动行区域（6 行 ≈ 228px），名称 / 说明 / 底部按钮始终可见 -->
          <div class="flex max-h-[228px] w-full flex-col gap-2 overflow-y-auto">
            <div v-for="(row, i) in form.rows" :key="i" class="flex items-center gap-2">
              <NInput v-model:value="row.key" placeholder="Header-Name" size="small" style="width: 130px; flex-shrink: 0" />
              <NInput v-model:value="row.value" placeholder="值" size="small" style="flex: 1" />
              <NButton size="small" quaternary type="error" title="移除该行" @click="removeRow(i)">
                <template #icon><NIcon :component="CloseOutline" /></template>
              </NButton>
            </div>
          </div>
          <NButton size="small" dashed block @click="addRow">
            <template #icon><NIcon :component="AddOutline" /></template>添加请求头
          </NButton>
          <div class="text-xs leading-normal text-faint">环境头为覆盖语义：同名头（含 cookie / authorization / x-api-key，如反代鉴权场景）会替换默认值与透传的客户端头；传输头（content-type / host 等）受网关保护；值中的 <span class="mono">{key}</span> 会替换为当次使用的供应商密钥</div>
        </div>
      </NFormItem>
    </FormModal>
  </div>
</template>

