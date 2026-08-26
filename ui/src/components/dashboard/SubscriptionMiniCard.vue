<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NIcon, NPopselect } from 'naive-ui'
import { SwapHorizontalOutline } from '@vicons/ionicons5'
import { useSubscriptionAccountsStore } from '../../stores'
import { LS_KEYS } from '../../utils/storage'
import { SUBSCRIPTION_PLATFORMS } from '../../utils/platforms'
import { useGuardedAction } from '../../composables/useGuardedAction'
import KpiCard from '../KpiCard.vue'
import UsageGauge from '../UsageGauge.vue'

// 订阅用量卡（总览第 4 格）：平台切换 / 账号胶囊 / 用量表盘，自成一体。
// 数据自加载（不依赖页面编排），平台与账号选择持久化 localStorage（键见 utils/storage.ts）。
const GO_ACC_KEY = LS_KEYS.subAccount
const GO_PF_KEY = LS_KEYS.subPlatform

const router = useRouter()
const oc = useSubscriptionAccountsStore()
const { guard } = useGuardedAction()

onMounted(() => {
  oc.load().catch(() => {})
})

const platformOpts = SUBSCRIPTION_PLATFORMS.map(({ value, label }) => ({ label, value }))
const selPlatform = ref<string>(localStorage.getItem(GO_PF_KEY) ?? 'opencode')
watch(selPlatform, (v) => localStorage.setItem(GO_PF_KEY, v))
const selectedId = ref<string | null>(localStorage.getItem(GO_ACC_KEY))

// 切换器只列有账号的平台；所选平台无账号（被删除）时回落到第一个有账号的平台
const availPlatforms = computed(() => platformOpts.filter((o) => oc.list.some((a) => a.platform === o.value)))
const curPlatform = computed(() =>
  oc.list.some((a) => a.platform === selPlatform.value)
    ? selPlatform.value
    : (availPlatforms.value[0]?.value ?? 'opencode'),
)
const ocAccounts = computed(() => oc.list.filter((a) => a.platform === curPlatform.value))
const ocCurrentAccount = computed(() => {
  const list = ocAccounts.value
  return (
    list.find((a) => a.id === selectedId.value) ??
    list.find((a) => a.is_default) ??
    list[0] ??
    null
  )
})
function pickAccount(id: string) {
  selectedId.value = id
  localStorage.setItem(GO_ACC_KEY, id)
}
// 当前平台显示名（无账号回落时切换器选项为空，这里始终有名字可显示）
const curPlatformLabel = computed(
  () => platformOpts.find((o) => o.value === curPlatform.value)?.label ?? 'OpenCode Go',
)

const ocRefreshing = ref(false)
const refreshOc = guard(() => oc.queryUsage(ocCurrentAccount.value!.id), {
  busy: ocRefreshing,
  success: '已获取最新用量',
  error: '查询失败',
})
</script>

<template>
  <KpiCard>
    <template #label>
      <!-- 平台切换：显示平台名 + 切换图标，点击弹出选项列表 -->
      <NPopselect v-if="oc.list.length" v-model:value="selPlatform" :options="availPlatforms" trigger="click">
        <span class="pfbtn" title="选择平台">
          {{ curPlatformLabel }}
          <NIcon :component="SwapHorizontalOutline" :size="12" />
        </span>
      </NPopselect>
    </template>
    <template #extra>
      <span class="lk" @click="router.push('/subscription')">订阅页 →</span>
    </template>

    <template v-if="!oc.list.length">
      <div class="gempty">
        <span class="empty">未配置账号</span>
        <NButton size="tiny" type="primary" @click="router.push('/subscription')">添加</NButton>
      </div>
    </template>
    <template v-else>
      <div class="accs">
        <span
          v-for="a in ocAccounts"
          :key="a.id"
          class="acc"
          :class="{ on: a.id === ocCurrentAccount?.id }"
          :title="a.last_query_ok === false ? `上次查询失败：${a.last_error || '未知原因'}` : a.label"
          @click="pickAccount(a.id)"
        >
          <i v-if="a.last_query_ok === false" class="errdot" />{{ a.label }}
        </span>
        <span class="acc add" title="添加账号" @click="router.push('/subscription')">＋</span>
      </div>
      <UsageGauge
        :groups="ocCurrentAccount?.last_groups"
        :updated-at="ocCurrentAccount?.last_query_at ?? null"
        show-refresh
        :refreshing="ocRefreshing"
        @refresh="refreshOc"
      />
    </template>
  </KpiCard>
</template>

<style scoped>
.pfbtn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-default);
  cursor: pointer;
  white-space: nowrap;
}
.pfbtn:hover {
  color: var(--accent);
}
.lk {
  font-size: 11px;
  color: var(--accent);
  cursor: pointer;
  font-weight: 400;
}
.gempty {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 24px 4px;
}
.empty {
  color: var(--text-faint);
  font-size: 12px;
}
.accs {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  align-items: center;
  margin: 10px 0;
}
.acc {
  font-size: 11px;
  padding: 3.5px 11px;
  border-radius: var(--radius-pill);
  background: var(--surface-panel2);
  color: var(--text-muted);
  border: 1px solid var(--border-hairline);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  white-space: nowrap;
}
.acc:hover {
  color: var(--text-default);
}
.acc.on {
  background: var(--accent-tint);
  color: var(--accent);
  border-color: transparent;
  font-weight: 600;
}
.acc .errdot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--error);
  flex: none;
}
.acc.add {
  color: var(--text-faint);
  padding: 3.5px 9px;
}
</style>
