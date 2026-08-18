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
import SectionCard from '../components/SectionCard.vue'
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
function copy(text: string) {
  navigator.clipboard?.writeText(text)
  message.success('已复制')
}
</script>

<template>
  <div class="page">
    <PageHeader title="网关密钥" description="客户端调用网关的凭证">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览</NTag>
        <NButton type="primary" @click="openCreate">
          <template #icon><NIcon :component="AddOutline" /></template>新建密钥
        </NButton>
      </template>
    </PageHeader>

    <SectionCard :fill="true" :body-flex="true">
      <NDataTable
        class="tbl"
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
    </SectionCard>

    <NModal v-model:show="showCreate" preset="card" style="width: 480px" title="新建网关密钥">
      <div v-if="!createdKey">
        <NInput v-model:value="newName" placeholder="名称（如：个人主力）" />
        <NAlert type="info" :bordered="false" class="alert-gap">完整密钥仅展示一次，请妥善保存。</NAlert>
      </div>
      <div v-else class="created">
        <NIcon :component="CheckmarkCircleOutline" size="40" :color="'var(--success)'" />
        <div class="ck mono">{{ createdKey }}</div>
        <NButton type="primary" block @click="copy(createdKey!)">
          <template #icon><NIcon :component="CopyOutline" /></template>复制
        </NButton>
      </div>
      <template #footer>
        <div class="modal-foot">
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
.page {
  width: 100%;
  /* NScrollbar 内部高度链不可靠（.n-scrollbar-content 高度 auto），这里用视口高度
     直接给定：header(44) + app 边框(2) + content 内边距(20×2) = 88 */
  height: calc(100vh - 88px);
  display: flex;
  flex-direction: column;
}
.tbl {
  flex: 1 1 0%;
  min-height: 0;
}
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
.alert-gap {
  margin-top: 12px;
}
.created {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: 8px 0;
}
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
.modal-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
