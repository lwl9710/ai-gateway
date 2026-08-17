<script setup lang="ts">
import { onMounted, ref, h } from 'vue'
import {
  NButton, NIcon, NDataTable, NEmpty, NSpace, NPopconfirm, NTag,
  type DataTableColumns,
} from 'naive-ui'
import { FolderOpenOutline, DownloadOutline, ResizeOutline, TrashOutline, RefreshOutline } from '@vicons/ionicons5'
import {
  isTauri, dataFilesInfo, openDir, revealPath, backupDb, vacuumDb, resetAllData,
  listLogFiles, clearLogFiles, type DataFilesInfo, type LogFilesInfo,
} from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatBytes, formatTime } from '../utils/format'
import PageHeader from '../components/PageHeader.vue'
import SectionCard from '../components/SectionCard.vue'

const { guard } = useGuardedAction()
const info = ref<DataFilesInfo | null>(null)
const logFiles = ref<LogFilesInfo | null>(null)

const fileColumns: DataTableColumns<{ name: string; size_bytes: number; modified_ts: number }> = [
  { title: '文件名', key: 'name', render: (row) => h('span', { class: 'mono' }, row.name) },
  { title: '大小', key: 'size', align: 'right', render: (row) => h('span', { class: 'muted' }, formatBytes(row.size_bytes)) },
  { title: '修改时间', key: 'modified', render: (row) => h('span', { class: 'muted' }, formatTime(row.modified_ts)) },
]

const loadInfo = guard(() => dataFilesInfo().then((r) => (info.value = r)), { error: '读取数据文件信息失败' })
const loadLogFiles = guard(() => listLogFiles().then((r) => (logFiles.value = r)), { error: '读取日志文件失败' })

onMounted(() => {
  loadInfo()
  loadLogFiles()
})

const doOpen = guard(async (path?: string) => {
  if (!path) return
  await openDir(path)
}, { error: '打开失败' })
const doReveal = guard(async (path?: string) => {
  if (!path) return
  await revealPath(path)
}, { error: '定位失败' })

const doBackup = guard(() => backupDb(), {
  success: (p) => `已备份到 ${p}`,
  error: '备份失败',
  after: loadInfo,
})
const doVacuum = guard(() => vacuumDb(), { success: '已压缩数据库', error: '压缩失败', after: loadInfo })
const doReset = guard(() => resetAllData(), {
  success: '已清空全部业务数据（网络设置与主密钥保留）',
  error: '重置失败',
  after: loadInfo,
})
const doClearExpired = guard(() => clearLogFiles('expired'), {
  success: (r) => (r.removed > 0 ? `已清理 ${r.removed} 个过期日志文件（释放 ${formatBytes(r.freed_bytes)}）` : '没有需要清理的过期日志文件'),
  error: '清理失败',
  after: loadLogFiles,
})
const doClearAll = guard(() => clearLogFiles('all'), {
  success: (r) => (r.removed > 0 ? `已清理 ${r.removed} 个日志文件（释放 ${formatBytes(r.freed_bytes)}）` : '没有可清理的归档日志文件'),
  error: '清理失败',
  after: loadLogFiles,
})
</script>

<template>
  <div class="page">
    <PageHeader title="缓存管理" description="数据文件与诊断日志">
      <template #actions>
        <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览模式（无真实文件）</NTag>
      </template>
    </PageHeader>

    <div class="stack">
      <!-- 数据文件 -->
      <SectionCard title="数据文件">
        <template #actions>
          <NButton size="small" quaternary @click="loadInfo">
            <template #icon><NIcon :component="RefreshOutline" /></template>刷新
          </NButton>
        </template>
        <div class="row">
          <span class="label">数据目录</span>
          <span class="value mono">{{ info?.data_dir || '-' }}</span>
          <NButton size="tiny" quaternary @click="doReveal(info?.db_path)">打开</NButton>
        </div>
        <div class="row">
          <span class="label">数据库</span>
          <span class="value mono">{{ info?.db_path || '-' }}</span>
          <NTag size="small" :bordered="false" type="info">{{ formatBytes(info?.db_size_bytes ?? 0) }}</NTag>
        </div>
        <div class="row">
          <span class="label">主密钥</span>
          <span class="value mono">{{ info?.key_path || '-' }}</span>
          <NTag size="small" :bordered="false" type="warning">敏感·勿外传</NTag>
        </div>

        <NSpace class="actions">
          <NButton size="small" @click="doReveal(info?.db_path)">
            <template #icon><NIcon :component="FolderOpenOutline" /></template>打开数据目录
          </NButton>
          <NButton size="small" @click="doBackup">
            <template #icon><NIcon :component="DownloadOutline" /></template>备份数据库
          </NButton>
          <NPopconfirm @positive-click="doVacuum">
            <template #trigger>
              <NButton size="small">
                <template #icon><NIcon :component="ResizeOutline" /></template>压缩 (VACUUM)
              </NButton>
            </template>
            将重建数据库文件以回收空间，期间网关请求可能短暂阻塞，确定继续？
          </NPopconfirm>
          <NPopconfirm @positive-click="doReset">
            <template #trigger>
              <NButton size="small" type="error" ghost>
                <template #icon><NIcon :component="TrashOutline" /></template>重置全部数据
              </NButton>
            </template>
            将清空所有供应商、路由、密钥与日志（保留网络设置与主密钥），此操作不可恢复，确定继续？
          </NPopconfirm>
        </NSpace>
      </SectionCard>

      <!-- 诊断日志文件 -->
      <SectionCard title="诊断日志文件">
        <template #actions>
          <NButton size="small" quaternary @click="loadLogFiles">
            <template #icon><NIcon :component="RefreshOutline" /></template>刷新
          </NButton>
        </template>
        <div class="row">
          <span class="label">日志目录</span>
          <span class="value mono">{{ logFiles?.dir || '-' }}</span>
          <NButton size="tiny" quaternary @click="doOpen(logFiles?.dir)">打开</NButton>
        </div>
        <NDataTable
          class="file-table"
          :columns="fileColumns"
          :data="logFiles?.files || []"
          :row-key="(row) => row.name"
        >
          <template #empty>
            <NEmpty description="暂无日志文件" />
          </template>
        </NDataTable>
        <NSpace class="actions sec">
          <NPopconfirm @positive-click="doClearExpired">
            <template #trigger>
              <NButton size="small">
                <template #icon><NIcon :component="TrashOutline" /></template>清理过期
              </NButton>
            </template>
            将删除超过保留天数的归档日志文件，确定继续？
          </NPopconfirm>
          <NPopconfirm @positive-click="doClearAll">
            <template #trigger>
              <NButton size="small" type="error" ghost>
                <template #icon><NIcon :component="TrashOutline" /></template>全部清空
              </NButton>
            </template>
            将删除所有归档日志文件（当天文件保留），确定继续？
          </NPopconfirm>
        </NSpace>
      </SectionCard>
    </div>
  </div>
</template>

<style scoped>
.page {
  width: 100%;
}
.stack {
  margin-top: 16px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 0;
  font-size: 13px;
}
.label {
  color: var(--text-muted);
  width: 64px;
  flex: none;
}
.value {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-strong);
}
.actions {
  margin-top: 16px;
}
.actions.sec {
  margin-top: 14px;
}
.file-table {
  margin-top: 10px;
}
:deep(.muted) {
  color: var(--text-muted);
}
</style>
