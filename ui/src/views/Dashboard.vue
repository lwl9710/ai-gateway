<script setup lang="ts">
// 总览页 · 玻璃拟态基准页：KPI 四卡（请求/成功率/Token/订阅用量）
// + 全宽趋势 + 明细双栏 ×2（供应商/模型 + 最近请求/供应商健康）。
// 统计卡片跟随页头筛选（模型 + 日期区间）；卡片内部逻辑拆分在 components/dashboard/。
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { NButton, NDatePicker, NIcon, NSelect, NSpin, NTag } from 'naive-ui'
import { RefreshOutline } from '@vicons/ionicons5'
import { useUsageStore, useLogsStore, useGatewayKeysStore, useProvidersStore, type UsagePreset } from '../stores'
import { isTauri } from '../api'
import { useGuardedAction } from '../composables/useGuardedAction'
import { formatNumber } from '../utils/format'
import PageHeader from '../components/PageHeader.vue'
import GlassCard from '../components/ui/GlassCard.vue'
import KpiCard from '../components/KpiCard.vue'
import SparkLine from '../components/ui/SparkLine.vue'
import SuccessRateCard from '../components/dashboard/SuccessRateCard.vue'
import TokenCard from '../components/dashboard/TokenCard.vue'
import SubscriptionMiniCard from '../components/dashboard/SubscriptionMiniCard.vue'
import TrendChart from '../components/dashboard/TrendChart.vue'
import ProviderPieChart from '../components/dashboard/ProviderPieChart.vue'
import ModelBarChart from '../components/dashboard/ModelBarChart.vue'
import RecentRequestsList from '../components/dashboard/RecentRequestsList.vue'
import ProviderHealthList from '../components/dashboard/ProviderHealthList.vue'

const usage = useUsageStore()
const logs = useLogsStore()
const gwKeys = useGatewayKeysStore()
const providers = useProvidersStore()
const router = useRouter()
const { guard } = useGuardedAction()

// 订阅账号数据由 SubscriptionMiniCard 自加载，此处不再编排
const loadPage = guard(async () => {
  await Promise.all([usage.load(), usage.loadModels(), logs.load(), gwKeys.load(), providers.load()])
}, { error: '加载失败' })
onMounted(loadPage)

// ===== 筛选（模型 + 日期区间）：作用于 KPI / 趋势 / 占比图；live 卡片不跟随 =====
const presetOptions = [
  { label: '今日', value: 'today' },
  { label: '近 7 天', value: '7d' },
  { label: '近 30 天', value: '30d' },
  { label: '全部', value: 'all' },
  { label: '自定义', value: 'custom' },
]
const modelOptions = computed(() => usage.models.map((m) => ({ label: m, value: m })))
/** 区间文案：KPI 标题 / 占比条悬浮标题共用 */
const rangeLabel = computed(
  () => ({ today: '今日', '7d': '近 7 天', '30d': '近 30 天', all: '累计', custom: '区间' })[usage.preset],
)
const onPreset = (v: UsagePreset) => usage.setFilter({ preset: v })
const onCustomRange = (v: [number, number] | null) => usage.setFilter({ customRange: v })
const onModel = (v: string[]) => usage.setFilter({ model: v })

// 手动刷新统计（含模型选项）：与 500ms 最短展示时长并跑保证旋转动画可感知，同日志页
const refreshing = ref(false)
const refresh = guard(
  () => Promise.all([usage.load(), usage.loadModels(), new Promise((r) => setTimeout(r, 500))]),
  { busy: refreshing, error: '刷新失败' },
)

// ===== KPI 环比（今日 vs 昨日；仅「今日」预设显示，此时 daily 含昨日+今日两桶）=====
const t = computed(() => usage.totals)
function deltaOf(key: 'requests' | 'tokens'): number | null {
  const a = usage.daily
  if (a.length < 2) return null
  const x = a[a.length - 2][key]
  const y = a[a.length - 1][key]
  return x > 0 ? (y - x) / x : null
}
const showDelta = computed(() => usage.preset === 'today')
const reqDelta = computed(() => (showDelta.value ? deltaOf('requests') : null))
const tokDelta = computed(() => (showDelta.value ? deltaOf('tokens') : null))

const recent = computed(() => logs.list.slice(0, 6))
</script>

<template>
  <div class="page">
    <div v-if="usage.loading && !usage.totals" class="page-loading"><NSpin /></div>

    <template v-else>
      <PageHeader title="总览" description="网关实时运行状态、用量与请求趋势">
        <template #actions>
          <NTag v-if="!isTauri" size="small" :bordered="false" type="warning">独立预览（假数据）</NTag>
          <!-- 筛选控件组：small 控件高 28px，与日志页筛选行同节奏；定宽套壳同日志页 -->
          <div class="w-[110px]">
            <NSelect :value="usage.preset" :options="presetOptions" size="small" @update:value="onPreset" />
          </div>
          <div v-if="usage.preset === 'custom'" class="w-[240px]">
            <NDatePicker
              :value="usage.customRange"
              type="daterange"
              size="small"
              clearable
              @update:value="onCustomRange"
            />
          </div>
          <div class="w-[220px]">
            <NSelect
              :value="usage.model"
              :options="modelOptions"
              placeholder="模型（上游）"
              multiple
              clearable
              filterable
              max-tag-count="responsive"
              size="small"
              @update:value="onModel"
            />
          </div>
          <NButton size="small" :class="{ spin: refreshing }" :disabled="refreshing" @click="refresh">
            <template #icon><NIcon :component="RefreshOutline" /></template>刷新
          </NButton>
        </template>
      </PageHeader>

      <!-- KPI 四卡 -->
      <div class="kpis">
        <KpiCard :delta="reqDelta">
          <template #label>{{ rangeLabel }}请求</template>
          <div class="kpi-value">{{ formatNumber(t?.requests ?? 0) }}</div>
          <SparkLine :values="usage.daily.map((d) => d.requests)" />
        </KpiCard>

        <SuccessRateCard :total="t?.requests ?? null" :success-count="t?.success_count ?? null" :range-label="rangeLabel" />

        <TokenCard :totals="t" :delta="tokDelta" :label="`${rangeLabel} Token`" />

        <SubscriptionMiniCard />
      </div>

      <!-- 趋势占满宽度 -->
      <GlassCard :title="`${rangeLabel}趋势`" description="请求 / 日">
        <template #actions><span class="lk" @click="router.push('/logs')">明细 →</span></template>
        <div v-if="!usage.daily.length" class="empty">暂无数据</div>
        <TrendChart v-else :days="usage.daily" />
      </GlassCard>

      <!-- 明细双栏①：供应商占比 + 模型条 -->
      <div class="grid">
        <GlassCard title="按供应商" description="请求占比">
          <template #actions><span class="lk" @click="router.push('/logs')">明细 →</span></template>
          <div v-if="!usage.byProvider.length" class="empty">暂无数据</div>
          <ProviderPieChart v-else :rows="usage.byProvider" />
        </GlassCard>

        <GlassCard title="按模型" description="累计">
          <template #actions><span class="lk" @click="router.push('/logs')">分布 →</span></template>
          <div v-if="!usage.byModel.length" class="empty">暂无数据</div>
          <ModelBarChart v-else :rows="usage.byModel" />
        </GlassCard>
      </div>

      <!-- 明细双栏②：最近请求 + 供应商健康 -->
      <div class="grid">
        <GlassCard title="最近请求" description="Live">
          <template #actions><span class="lk" @click="router.push('/logs')">全部 →</span></template>
          <RecentRequestsList :logs="recent" :clients="gwKeys.list" />
        </GlassCard>

        <GlassCard title="供应商健康" description="密钥池">
          <template #actions><span class="lk" @click="router.push('/providers')">管理 →</span></template>
          <ProviderHealthList :providers="providers.list" />
        </GlassCard>
      </div>
    </template>
  </div>
</template>

<style scoped>
/* 仅剩页面编排布局；卡片/占比条/走势线样式全在组件内 */
.page {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.page-loading {
  display: flex;
  justify-content: center;
  padding: 90px 0;
}
.kpis {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
}
.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.lk {
  font-size: 12px;
  color: var(--accent);
  cursor: pointer;
}
/* 刷新按钮加载中：图标持续旋转 + 禁用防重入；disabled 半透明会盖住动效，恢复全不透明（同日志页） */
.spin {
  --n-opacity-disabled: 1;
}
.spin :deep(svg) {
  animation: refspin 0.9s linear infinite;
}
/* @keyframes refspin 在 global.css（与日志页 / UsageGauge 刷新按钮共用） */
.lk:hover {
  text-decoration: underline;
}
.empty {
  color: var(--text-faint);
  font-size: 12px;
  padding: 8px 0;
}

/* ===== 响应式：窗口收窄时的降级顺序 =====
 * ≤1100px：KPI 四卡 → 2×2   ≤900px：明细双栏 → 单列   ≤520px：KPI → 单列 */
@media (max-width: 1100px) {
  .kpis {
    grid-template-columns: repeat(2, 1fr);
  }
}
@media (max-width: 900px) {
  .grid {
    grid-template-columns: 1fr;
  }
}
@media (max-width: 520px) {
  .kpis {
    grid-template-columns: 1fr;
  }
}
</style>
