<script setup lang="ts">
import { onMounted, ref, h } from 'vue'
import {
  NButton, NIcon, NSwitch, NTag, NModal, NInput, NAlert, NPopconfirm, NDataTable, NEmpty, useMessage,
  type DataTableColumns,
} from 'naive-ui'
import { AddOutline, CopyOutline, CheckmarkCircleOutline, TrashOutline } from '@vicons/ionicons5'
import { useGatewayKeysStore } from '../stores'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatNumber, formatUsdAgg, formatTime } from '../utils/format'
import { isTauri } from '../api'
import PageHeader from '../components/PageHeader.vue'
import GlassCard from '../components/ui/GlassCard.vue'
import TokNum from '../components/TokNum.vue'

const store = useGatewayKeysStore()
const message = useMessage()
const { guard } = useGuardedAction()

const loadPage = guard(() => store.load(), { error: '加载失败' })
onMounted(loadPage)

const setEnabled = guard((id: string, enabled: boolean) => store.setEnabled(id, enabled))
const remove = guard((id: string) => store.remove(id), { success: '已删除', error: '删除失败' })

type GwRow = (typeof store.list)[number]
const columns: DataTableColumns<GwRow> = [
  {
    title: '名称',
    key: 'name',
    render: (row) => h('span', { class: 'name' }, row.name),
  },
  {
    title: '前缀',
    key: 'prefix',
    render: (row) => h('span', { class: 'mono' }, `${row.prefix}***`),
  },
  {
    title: '请求数',
    key: 'requests',
    align: 'right',
    render: (row) => h('span', { class: 'muted' }, formatNumber(row.requests)),
  },
  {
    title: 'Token',
    key: 'tokens',
    align: 'right',
    width: 120,
    // TokNum 组件：点击切 缩写/精确值 + 悬浮明细（与总览大数、请求日志 Token 列同款）
    render: (row) =>
      h(TokNum, {
        value: row.tokens,
        placement: 'left',
        detail: {
          input: row.prompt_tokens,
          output: row.completion_tokens,
          cacheWrite: row.cache_creation_tokens,
          cacheRead: row.cache_read_tokens,
        },
      }),
  },
  {
    title: '费用',
    key: 'cost',
    align: 'right',
    render: (row) => formatUsdAgg(row.cost_usd),
  },
  {
    title: '创建',
    key: 'created',
    render: (row) => h('span', { class: 'muted' }, formatTime(row.created_at)),
  },
  {
    title: '启用',
    key: 'enabled',
    align: 'center',
    render: (row) =>
      h(NSwitch, {
        size: 'small',
        value: row.enabled,
        'onUpdate:value': (v: boolean) => setEnabled(row.id, v),
      }),
  },
  {
    title: '',
    key: 'actions',
    align: 'right',
    render: (row) =>
      h(
        NPopconfirm,
        { onPositiveClick: () => remove(row.id) },
        {
          trigger: () =>
            h(
              NButton,
              { size: 'tiny', quaternary: true, circle: true, type: 'error' },
              { icon: () => h(NIcon, { component: TrashOutline }) },
            ),
          default: () => '删除该网关密钥？此操作不可撤销。',
        },
      ),
  },
]

const showCreate = ref(false)
const newName = ref('')
const createdKey = ref<string | null>(null)
const creating = ref(false)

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
  if (creating.value) return
  creating.value = true
  try {
    createdKey.value = await store.create(newName.value.trim())
    message.success('已创建')
  } catch (e) {
    message.error('创建失败：' + String(e))
  } finally {
    creating.value = false
  }
}
async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    message.success('已复制')
  } catch {
    message.error('复制失败，请手动选择复制')
  }
}
</script>

<template>
  <!-- 视口高度直接给定：topnav(52) + app 边框(2) + content 内边距(20×2) = 94；
       NScrollbar 内部高度链不可靠，不能用 height:100% -->
  <div class="flex h-[calc(100vh-94px)] w-full flex-col">
    <PageHeader title="网关密钥" description="客户端调用网关的凭证">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览</NTag>
        <NButton type="primary" @click="openCreate">
          <template #icon><NIcon :component="AddOutline" /></template>新建密钥
        </NButton>
      </template>
    </PageHeader>

    <GlassCard :fill="true" :body-flex="true">
      <NDataTable
        class="min-h-0 flex-1"
        flex-height
        :loading="store.loading"
        :columns="columns"
        :data="store.list"
        :row-key="(row) => row.id"
        :row-class-name="(row) => (row.enabled ? '' : 'off')"
      >
        <template #empty>
          <NEmpty description="暂无网关密钥" />
        </template>
      </NDataTable>
    </GlassCard>

    <NModal v-model:show="showCreate" preset="card" style="width: 480px" title="新建网关密钥">
      <div v-if="!createdKey">
        <NInput v-model:value="newName" placeholder="名称（如：个人主力）" />
        <NAlert type="info" :bordered="false" class="mt-3">完整密钥仅展示一次，请妥善保存。</NAlert>
      </div>
      <div v-else class="flex flex-col items-center gap-3.5 py-2">
        <NIcon :component="CheckmarkCircleOutline" size="40" :color="'var(--success)'" />
        <div class="ck mono">{{ createdKey }}</div>
        <NButton type="primary" block @click="copy(createdKey!)">
          <template #icon><NIcon :component="CopyOutline" /></template>复制
        </NButton>
      </div>
      <template #footer>
        <div class="flex justify-end gap-2">
          <template v-if="!createdKey">
            <NButton @click="showCreate = false">取消</NButton>
            <NButton type="primary" :loading="creating" @click="doCreate">生成</NButton>
          </template>
          <NButton v-else type="primary" @click="showCreate = false">我已保存</NButton>
        </div>
      </template>
    </NModal>
  </div>
</template>

<style scoped>
/* 单元格内容由 NDataTable render 生成，需 :deep 穿透 scoped 边界 */
:deep(.name) {
  font-weight: 600;
  color: var(--text-strong);
}
:deep(.muted) {
  color: var(--text-muted);
}
:deep(.mono) {
  font-family: 'JetBrains Mono', Consolas, monospace;
}
:deep(.off) {
  opacity: 0.45;
}
/* 新建成功后的密钥展示框 */
.ck {
  font-size: 17px;
  font-weight: 600;
  padding: 12px;
  border-radius: var(--radius-control);
  background: var(--success-tint);
  color: var(--text-strong);
  width: 100%;
  text-align: center;
  word-break: break-all;
}
</style>
