<script setup lang="ts">
// 总览 · 方案 27「卡片矩阵」：4 KPI 卡（请求 / 成功率 / Token / Go 用量）
// + 全宽 7 日趋势 + 双栏明细 ×2（供应商占比/模型条 + 最近请求/供应商健康）。
// 按已确认的取舍：无流量拓扑、无费用指标；图表 ECharts 按需注册（utils/echarts）。
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { NSpin, NButton, NIcon } from 'naive-ui'
import { RefreshOutline } from '@vicons/ionicons5'
import { useUsageStore, useLogsStore, useGatewayKeysStore, useOcAccountsStore, useProvidersStore } from '../stores'
import { useNow } from '../composables/useNow'
import { useGuardedAction } from '../composables/useGuardedAction'
import { useChartTheme } from '../composables/useTheme'
import { formatNumber, formatMs, fmtSecondsZh } from '../utils/format'
import { brandColor } from '../utils/brand'
import { graphic, type EChartsCoreOption } from '../utils/echarts'
import EChart from '../components/EChart.vue'
import KeyPoolBar from '../components/KeyPoolBar.vue'
import TokNum from '../components/TokNum.vue'

const usage = useUsageStore()
const logs = useLogsStore()
const gwKeys = useGatewayKeysStore()
const oc = useOcAccountsStore()
const providers = useProvidersStore()
const router = useRouter()
const { guard } = useGuardedAction()
const now = useNow()
const { palette } = useChartTheme()

const MONO_FONT = "'JetBrains Mono', Consolas, monospace"

const loadPage = guard(async () => {
  await Promise.all([usage.load(), logs.load(), gwKeys.load(), oc.load(), providers.load()])
}, { error: '加载失败' })
onMounted(loadPage)

// ===== KPI 三卡（今日口径）=====
const t = computed(() => usage.totals)
function deltaOf(key: 'requests' | 'tokens'): number | null {
  const a = usage.daily
  if (a.length < 2) return null
  const x = a[a.length - 2][key]
  const y = a[a.length - 1][key]
  return x > 0 ? (y - x) / x : null
}
function fmtDelta(d: number | null): string {
  if (d == null) return ''
  return (d >= 0 ? '↑ ' : '↓ ') + Math.abs(d * 100).toFixed(1) + '%'
}
const reqDelta = computed(() => deltaOf('requests'))
const tokDelta = computed(() => deltaOf('tokens'))

// KPI 卡迷你走势：手写 SVG（几行 path，不值得上图表库）
function sparkPath(vals: number[], w = 100, h = 24): string {
  if (vals.length < 2) return ''
  const max = Math.max(1, ...vals)
  return vals
    .map((v, i) => `${i === 0 ? 'M' : 'L'} ${((i * w) / (vals.length - 1)).toFixed(1)} ${(2 + (h - 5) * (1 - v / max)).toFixed(1)}`)
    .join(' ')
}
const reqPath = computed(() => sparkPath(usage.daily.map((d) => d.requests)))

// 成功率卡占比条：成功 / 失败两段（段宽=请求数占比），数据与上方大数同口径
const succBreak = computed(() => {
  const total = t.value?.requests ?? 0
  const fail = Math.max(0, total - (t.value?.success_count ?? 0))
  return {
    ok: t.value?.success_count ?? 0,
    fail,
    total,
    okPct: total ? (t.value!.success_count / total) * 100 : 0,
    failPct: total ? (fail / total) * 100 : 0,
  }
})

// 今日 Token 明细：输入（未缓存 prompt）/ 输出 / 缓存（写入+命中），配 KPI 卡占比条；大数可点击切换精度
const tokBreak = computed(() => {
  const tt = usage.totals
  const input = tt?.prompt_tokens ?? 0
  const output = tt?.completion_tokens ?? 0
  const cache = (tt?.cache_creation_tokens ?? 0) + (tt?.cache_read_tokens ?? 0)
  const total = input + output + cache
  return {
    input,
    output,
    cache,
    total,
    // 占比只用于条形宽度；total=0 时全部归零，避免除零
    inPct: total ? (input / total) * 100 : 0,
    outPct: total ? (output / total) * 100 : 0,
    cachePct: total ? (cache / total) * 100 : 0,
  }
})

// 三段读数（上行/下行共用一套数据）。大数交给 TokNum 组件（点击切 缩写/精确值 + 悬浮明细），
// 上下行读数固定不变。
const tokSegs = computed(() => {
  const b = tokBreak.value
  return [
    { label: '输入', color: 'var(--tok-in)', num: b.input, pct: b.inPct },
    { label: '输出', color: 'var(--tok-out)', num: b.output, pct: b.outPct },
    { label: '缓存', color: 'var(--tok-cache)', num: b.cache, pct: b.cachePct },
  ]
})
// TokNum 悬浮明细（缓存拆 写入/命中）
const tokDetail = computed(() => {
  const tt = usage.totals
  return {
    input: tt?.prompt_tokens ?? 0,
    output: tt?.completion_tokens ?? 0,
    cacheWrite: tt?.cache_creation_tokens ?? 0,
    cacheRead: tt?.cache_read_tokens ?? 0,
  }
})

// ===== 矩阵①：7 日趋势（ECharts 折线面积 + tooltip）=====
const trendOption = computed<EChartsCoreOption>(() => {
  const p = palette()
  const days = usage.daily
  return {
    animationDuration: 300,
    grid: { left: 44, right: 16, top: 16, bottom: 26 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      axisPointer: { type: 'line', lineStyle: { color: p.axis } },
    },
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: days.map((d) => d.day),
      axisLine: { lineStyle: { color: p.axis } },
      axisTick: { show: false },
      axisLabel: { color: p.muted, fontSize: 10, fontFamily: MONO_FONT },
    },
    yAxis: {
      type: 'value',
      splitLine: { lineStyle: { color: p.split } },
      axisLabel: { color: p.muted, fontSize: 10, fontFamily: MONO_FONT, formatter: (v: number) => formatNumber(v) },
    },
    series: [
      {
        name: '请求',
        type: 'line',
        data: days.map((d) => d.requests),
        smooth: true,
        symbol: 'circle',
        symbolSize: 5,
        showSymbol: false,
        lineStyle: { width: 2.2, color: p.accent },
        itemStyle: { color: p.accent },
        areaStyle: {
          color: new graphic.LinearGradient(0, 0, 0, 1, [
            { offset: 0, color: p.areaFrom },
            { offset: 1, color: p.areaTo },
          ]),
        },
      },
    ],
  }
})

// ===== 矩阵④：按模型累计（ECharts 横向条形，品牌色）=====
const modelOption = computed<EChartsCoreOption>(() => {
  const p = palette()
  const rows = usage.byModel.slice(0, 6)
  return {
    animationDuration: 300,
    // 固定行高（34px/行）：模型数增减时条间距保持一致，不足整卡高度时底部自然留白
    grid: { left: 8, right: 60, top: 8, containLabel: true, height: rows.length * 34 },
    tooltip: {
      trigger: 'axis',
      // 条形较细（9px）：悬浮时不再画整行阴影带，tooltip 移到光标右上方，不压住条形
      axisPointer: { type: 'none' },
      position: (pt: number[]) => [pt[0] + 14, pt[1] - 32],
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      valueFormatter: (v: unknown) => formatNumber(Number(v)) + ' 次',
    },
    xAxis: { type: 'value', show: false },
    yAxis: {
      type: 'category',
      inverse: true,
      data: rows.map((r) => r.label),
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: { color: p.text2, fontSize: 10.5, fontFamily: MONO_FONT },
    },
    series: [
      {
        type: 'bar',
        barWidth: 16,
        itemStyle: { borderRadius: 8 },
        data: rows.map((r) => ({
          value: r.requests,
          itemStyle: { color: brandColor(r.label) },
        })),
        label: {
          show: true,
          position: 'insideRight',
          color: '#ffffff',
          fontSize: 10,
          fontFamily: MONO_FONT,
          formatter: (params: { value: number }) => formatNumber(params.value),
        },
      },
    ],
  }
})

// ===== 供应商请求占比（ECharts 环形，品牌色）=====
const providerOption = computed<EChartsCoreOption>(() => {
  const p = palette()
  const rows = usage.byProvider.slice(0, 6)
  const total = rows.reduce((s, r) => s + r.requests, 0)
  return {
    animationDuration: 300,
    color: rows.map((r) => brandColor(r.label)),
    tooltip: {
      trigger: 'item',
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      padding: [6, 10],
      textStyle: { color: p.text2, fontSize: 11, fontFamily: MONO_FONT },
      formatter: (params: { name: string; value: number; percent: number }) =>
        `${params.name}<br/>${formatNumber(params.value)} 次 · ${params.percent}%`,
    },
    legend: {
      orient: 'vertical',
      right: 4,
      top: 'center',
      itemWidth: 8,
      itemHeight: 8,
      itemGap: 9,
      icon: 'circle',
      textStyle: { color: p.text2, fontSize: 11 },
      formatter: (name: string) => {
        const r = rows.find((x) => x.label === name)
        return r && total ? `${name}  ${Math.round((r.requests / total) * 100)}%` : name
      },
    },
    series: [
      {
        type: 'pie',
        radius: ['62%', '86%'],
        center: ['32%', '50%'],
        avoidLabelOverlap: true,
        itemStyle: { borderColor: p.surface, borderWidth: 2, borderRadius: 4 },
        label: {
          show: true,
          position: 'center',
          formatter: () => (total ? formatNumber(total) + '\n总请求' : '暂无\n数据'),
          color: p.text,
          fontSize: 15,
          fontWeight: 600,
          lineHeight: 20,
          fontFamily: MONO_FONT,
        },
        emphasis: { label: { show: false } },
        data: rows.map((r) => ({ name: r.label, value: r.requests })),
      },
    ],
  }
})

// ===== 供应商健康（启用状态 + 密钥池可用率，无图表纯 DOM）=====
interface HealthRow {
  id: string
  name: string
  enabled: boolean
  active: number
  cooldown: number
  disabled: number
  total: number
  /** 可用率 = 可用密钥 / 全部密钥（未启用供应商恒 0，显示「停用」） */
  availPct: number
  cooldownSecs: number
}
const healthRows = computed<HealthRow[]>(() =>
  providers.list.map((p) => {
    const total = p.active_keys + p.cooldown_keys + p.disabled_keys
    return {
      id: p.id,
      name: p.name,
      enabled: p.enabled,
      active: p.active_keys,
      cooldown: p.cooldown_keys,
      disabled: p.disabled_keys,
      total,
      availPct: p.enabled && total ? Math.round((p.active_keys / total) * 100) : 0,
      cooldownSecs: p.cooldown_until ? Math.max(0, p.cooldown_until - now.value) : 0,
    }
  }),
)
// keypool 健康色与文本
function healthColor(h: HealthRow): string {
  if (!h.total) return 'var(--text-faint)'
  if (!h.enabled || h.active === 0) return 'var(--error)'
  if (h.availPct >= 80) return 'var(--success)'
  return 'var(--warning)'
}
function healthText(h: HealthRow): string {
  if (!h.total) return '无密钥'
  if (!h.enabled) return '已停用'
  if (h.active === 0) return '无可用密钥'
  return `${h.active}/${h.total} 可用`
}

// ===== 矩阵③：最近请求（含客户端名与 Token 数）=====
const recent = computed(() => logs.list.slice(0, 6))
function clientName(gatewayKeyId: string | null): string {
  return gwKeys.list.find((k) => k.id === gatewayKeyId)?.name ?? '—'
}
function tokOf(l: { prompt_tokens: number; completion_tokens: number; cache_creation_tokens?: number; cache_read_tokens?: number }): number {
  return l.prompt_tokens + l.completion_tokens + (l.cache_creation_tokens ?? 0) + (l.cache_read_tokens ?? 0)
}
const hhmm = (ts: number) => {
  const d = new Date(ts * 1000)
  const p = (x: number) => String(x).padStart(2, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())}`
}

// ===== 矩阵②：Go 用量完整卡（多账号 / 窗口 tab / 刷新 / 阈值变色 / 倒计时）=====
const GO_ACC_KEY = 'ai-gateway:go-account'
const ocTab = ref<'rolling' | 'weekly' | 'monthly'>('rolling')
const selectedId = ref<string | null>(localStorage.getItem(GO_ACC_KEY))

const ocCurrentAccount = computed(() => {
  const list = oc.list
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
const ocGroups = computed(() => ocCurrentAccount.value?.last_groups ?? [])
const ocCurrentGroup = computed(() => ocGroups.value.find((g) => g.name === ocTab.value) ?? null)
const ocRefreshing = ref(false)
const refreshOc = guard(() => oc.queryUsage(ocCurrentAccount.value!.id), {
  busy: ocRefreshing,
  success: '已获取最新用量',
  error: '查询失败',
})
function ocRemaining(): string {
  const a = ocCurrentAccount.value
  const g = ocCurrentGroup.value
  if (!a || !g || g.reset_in_sec == null) return g?.reset_text ?? '?'
  const baseTs = a.last_query_at ?? now.value
  return fmtSecondsZh(g.reset_in_sec - (now.value - baseTs))
}
const ocPctColor = (p: number) => (p >= 90 ? 'var(--error)' : p >= 80 ? 'var(--warning)' : 'var(--success)')
</script>

<template>
  <div class="page">
    <div v-if="usage.loading && !usage.totals" class="page-loading"><NSpin /></div>

    <template v-else>
      <!-- 页头 -->
      <div class="head">
        <div class="ht"><b>总览</b><span>网关实时运行状态、用量与请求趋势</span></div>
      </div>

      <!-- KPI 四卡：三指标 + Go 用量 -->
      <div class="kpis">
        <div class="kc">
          <div class="lb"><span>今日请求</span><span class="d" :class="reqDelta != null && reqDelta >= 0 ? 'up' : 'dn'">{{ fmtDelta(reqDelta) }}</span></div>
          <div class="v">{{ formatNumber(t?.requests ?? 0) }}</div>
          <svg v-if="reqPath" viewBox="0 0 100 24" preserveAspectRatio="none" class="spk"><path :d="reqPath" fill="none" stroke="var(--accent)" stroke-width="1.8" vector-effect="non-scaling-stroke" /></svg>
        </div>
        <div class="kc">
          <div class="lb"><span>成功率</span></div>
          <div class="v">{{ t && t.requests ? ((t.success_count / t.requests) * 100).toFixed(1) + '%' : '—' }}</div>
          <!-- 成功/失败占比条：结构与 tokbar 一致（同高/圆角/2px 段隙），底边同样与 Go 卡 gbar 对齐 -->
          <div class="tokpct mono">
            <template v-if="succBreak.total > 0">
              <span><i class="dot" style="background: var(--success)" />成功 {{ succBreak.okPct.toFixed(1) }}%</span>
              <span><i class="dot" style="background: var(--error)" />失败 {{ succBreak.failPct.toFixed(1) }}%</span>
            </template>
            <span v-else>—</span>
          </div>
          <div class="tokbar" title="今日请求构成：成功 / 失败">
            <i v-if="succBreak.okPct" :style="{ width: succBreak.okPct + '%', background: 'var(--success)' }" />
            <i v-if="succBreak.failPct" :style="{ width: succBreak.failPct + '%', background: 'var(--error)' }" />
          </div>
          <div class="tokleg mono">
            <template v-if="succBreak.total > 0">
              <span><i class="dot" style="background: var(--success)" />成功 {{ formatNumber(succBreak.ok) }}</span>
              <span><i class="dot" style="background: var(--error)" />失败 {{ formatNumber(succBreak.fail) }}</span>
            </template>
            <span v-else>暂无数据</span>
          </div>
        </div>
        <!-- 今日 Token：TokNum 大数（点击切 缩写/精确值 + 悬浮明细）；占比条与 Go 卡 gbar 同高底边对齐 -->
        <div class="kc">
          <div class="lb"><span>今日 Token</span><span class="d" :class="tokDelta != null && tokDelta >= 0 ? 'up' : 'dn'">{{ fmtDelta(tokDelta) }}</span></div>
          <TokNum class="v" :value="t?.tokens ?? 0" :detail="tokDetail" placement="bottom" />
          <!-- 输入/输出/缓存占比条：段间留 2px 空隙作次级编码（CVD 兜底）；上行百分比、下行缩写绝对值，不随点击变化 -->
          <div class="tokpct mono">
            <template v-if="tokBreak.total > 0">
              <span v-for="s in tokSegs" :key="s.label"><i class="dot" :style="{ background: s.color }" />{{ s.label }} {{ s.pct.toFixed(1) }}%</span>
            </template>
            <span v-else>—</span>
          </div>
          <div class="tokbar" title="今日 Token 构成：输入 / 输出 / 缓存">
            <i v-if="tokBreak.inPct" :style="{ width: tokBreak.inPct + '%', background: 'var(--tok-in)' }" />
            <i v-if="tokBreak.outPct" :style="{ width: tokBreak.outPct + '%', background: 'var(--tok-out)' }" />
            <i v-if="tokBreak.cachePct" :style="{ width: tokBreak.cachePct + '%', background: 'var(--tok-cache)' }" />
          </div>
          <div class="tokleg mono">
            <span v-for="s in tokSegs" :key="s.label"><i class="dot" :style="{ background: s.color }" />{{ s.label }} {{ formatNumber(s.num) }}</span>
          </div>
        </div>

        <!-- Go 用量（第 4 卡）：账号 / 窗口 / 刷新 / 阈值 / 倒计时 全保留 -->
        <div class="kc gocard">
          <div class="lb"><span>Go 用量</span><span class="lk" @click="router.push('/subscription')">订阅页 →</span></div>
          <template v-if="!oc.list.length">
            <div class="gempty">
              <span class="empty">未配置账号</span>
              <NButton size="tiny" type="primary" @click="router.push('/subscription')">添加</NButton>
            </div>
          </template>
          <template v-else>
            <div class="accs">
              <span
                v-for="a in oc.list"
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
            <div class="gomid">
              <span class="v mono" v-if="ocCurrentGroup" :style="{ color: ocPctColor(ocCurrentGroup.percent) }">{{ ocCurrentGroup.percent }}%</span>
              <span class="v mono" v-else>—</span>
              <span class="wtabs">
                <span :class="{ on: ocTab === 'rolling' }" @click="ocTab = 'rolling'">5小时</span>
                <span :class="{ on: ocTab === 'weekly' }" @click="ocTab = 'weekly'">周</span>
                <span :class="{ on: ocTab === 'monthly' }" @click="ocTab = 'monthly'">月</span>
              </span>
              <button class="refbtn" :class="{ spin: ocRefreshing }" title="刷新用量" :disabled="ocRefreshing" @click="refreshOc">
                <NIcon :component="RefreshOutline" :size="13" />
              </button>
            </div>
            <div class="gbar">
              <i v-if="ocCurrentGroup" :style="{ width: ocCurrentGroup.percent + '%', background: ocPctColor(ocCurrentGroup.percent) }" />
            </div>
            <div class="gfoot">
              <span>{{ ocCurrentGroup ? ocRemaining() + ' 后重置' : '尚未查询' }}</span>
              <span v-if="ocCurrentAccount?.last_query_at" class="mono">{{ hhmm(ocCurrentAccount.last_query_at) }} 更新</span>
            </div>
          </template>
        </div>
      </div>

      <!-- 趋势占满宽度 -->
      <div class="panel wide">
        <div class="pt"><b>7 日趋势</b><span>请求 / 日</span><span class="lk" @click="router.push('/logs')">明细 →</span></div>
        <EChart :option="trendOption" class="chart" />
      </div>

      <!-- 明细双栏①：供应商占比 + 模型条 -->
      <div class="grid">
        <div class="panel">
          <div class="pt"><b>按供应商</b><span>请求占比</span><span class="lk" @click="router.push('/logs')">明细 →</span></div>
          <div v-if="!usage.byProvider.length" class="empty">暂无数据</div>
          <EChart v-else :option="providerOption" class="chart" />
        </div>

        <div class="panel">
          <div class="pt"><b>按模型</b><span>累计</span><span class="lk" @click="router.push('/logs')">分布 →</span></div>
          <div v-if="!usage.byModel.length" class="empty">暂无数据</div>
          <EChart v-else :option="modelOption" class="chart" />
        </div>
      </div>

      <!-- 明细双栏②：最近请求 + 供应商健康 -->
      <div class="grid">
        <div class="panel">
          <div class="pt"><b>最近请求</b><span>Live</span><span class="lk" @click="router.push('/logs')">全部 →</span></div>
          <div v-if="!recent.length" class="empty">暂无请求</div>
          <div v-for="l in recent" :key="l.id" class="row4">
            <span class="t mono">{{ hhmm(l.ts) }}</span>
            <span class="pv"><i :style="{ background: brandColor(l.provider_name) }" /><b>{{ l.provider_name || '-' }}</b></span>
            <span class="m">{{ l.model || '-' }} · {{ clientName(l.gateway_key_id) }}</span>
            <span class="tok mono">{{ l.success ? formatNumber(tokOf(l)) : '—' }}</span>
            <span class="st mono" :class="l.success ? 'ok' : 'bad'">{{ l.success ? l.status || 200 : l.status || 'ERR' }}</span>
            <span class="lat mono">{{ l.success ? formatMs(l.latency_ms) : '—' }}</span>
          </div>
        </div>

        <div class="panel">
          <div class="pt"><b>供应商健康</b><span>密钥池</span><span class="lk" @click="router.push('/providers')">管理 →</span></div>
          <div v-if="!healthRows.length" class="empty">尚未配置供应商</div>
          <div v-for="h in healthRows" :key="h.id" class="hrow" :class="{ off: !h.enabled }" @click="router.push('/providers')">
            <span class="hname"><i :style="{ background: brandColor(h.name) }" />{{ h.name }}</span>
            <KeyPoolBar class="hbar" :active="h.active" :cooldown="h.cooldown" :disabled="h.disabled" :height="7" />
            <span class="hmeta mono" :style="{ color: healthColor(h) }">
              {{ healthText(h) }}<template v-if="h.cooldownSecs > 0"> · {{ h.cooldownSecs }}s</template>
            </span>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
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

/* 页头 */
.head {
  display: flex;
  align-items: center;
  gap: 12px;
}
.ht {
  display: flex;
  align-items: baseline;
  gap: 12px;
}
.ht b {
  font-size: 19px;
  font-weight: 700;
  color: var(--text-strong);
  letter-spacing: -0.01em;
}
.ht span {
  font-size: 12px;
  color: var(--text-faint);
}

/* KPI 四卡：三指标 + Go（同行等高，走势线贴底对齐） */
.kpis {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
}
.kc {
  background: var(--surface-elevated);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-card);
  padding: 15px 17px 10px;
  overflow: hidden;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.kc .lb {
  font-size: 12px;
  color: var(--text-faint);
  display: flex;
  justify-content: space-between;
  gap: 8px;
}
.kc .d {
  font: 600 11px 'JetBrains Mono', Consolas, monospace;
}
.kc .d.up {
  color: var(--success);
}
.kc .d.dn {
  color: var(--error);
}
.kc .d.mut {
  color: var(--text-faint);
}
.kc .v {
  font: 600 26px 'JetBrains Mono', Consolas, monospace;
  color: var(--text-strong);
  margin-top: 6px;
  letter-spacing: -0.01em;
  font-variant-numeric: tabular-nums;
}
.kc .spk {
  display: block;
  margin: auto -6px -2px;
  width: calc(100% + 12px);
  height: 24px;
}
/* 成功率卡 / 今日 Token 卡：占比条与 Go 用量卡 gbar 同高（10px）、底边对齐；
   上下两行读数固定（数值走文字色，色点携带系列身份） */
/* 大数是 TokNum 组件：class="v" 套上 KPI 大数字号，字号/字重/字距经 CSS 继承
   自然传入组件内数值 span，点击/悬浮/主题色效果全部组件自带，无需页面覆写 */
.kc .tokpct,
.kc .tokleg {
  display: flex;
  gap: 12px;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
}
.kc .tokpct {
  /* 底部锚定：把 百分比+条+图例 整组压到卡底，条形位置与 Go 卡 gbar 一致；padding 保底间距 */
  margin: auto 0 6px;
  padding-top: 8px;
}
.kc .tokleg {
  margin: 0 0 2px;
}
.kc .tokpct span,
.kc .tokleg span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.kc .tokpct .dot,
.kc .tokleg .dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
}
.kc .tokbar {
  display: flex;
  gap: 2px;
  height: 10px; /* 与 .gbar 同高 */
  border-radius: var(--radius-pill);
  background: var(--surface-2);
  overflow: hidden;
  margin: 0 0 8px; /* 下边距与 .gbar 一致，保证两卡条形底边对齐 */
}
.kc .tokbar i {
  display: block;
  height: 100%;
  border-radius: 3px;
  min-width: 3px;
}

/* 2×2 矩阵 */
.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.panel {
  background: var(--surface-elevated);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-card);
  padding: 14px 16px;
  min-width: 0;
}
.pt {
  display: flex;
  align-items: baseline;
  gap: 9px;
  margin-bottom: 10px;
}
.pt b {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-strong);
}
.pt span {
  font-size: 11.5px;
  color: var(--text-faint);
}
.pt .lk {
  margin-left: auto;
  font-size: 12px;
  color: var(--accent);
  cursor: pointer;
}
.chart {
  height: 216px;
}

/* Go 用量卡 */
.gempty {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 24px 4px;
}
.empty {
  color: var(--text-faint);
  font-size: 12px;
  padding: 8px 0;
}
.accs {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  /* 与标题行 / 百分比行等距 */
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
/* Go 用量（KPI 第 4 卡）：百分比 + 窗口 tab + 刷新 同行 */
.gocard .lk {
  font-size: 11px;
  color: var(--accent);
  cursor: pointer;
  font-weight: 400;
}
.gomid {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 2px 0;
}
.gomid .v {
  font-size: 26px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.01em;
}
.wtabs {
  display: inline-flex;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-control);
  overflow: hidden;
  margin-left: auto;
}
.wtabs span {
  text-align: center;
  font-size: 11px;
  padding: 3.5px 8px;
  color: var(--text-faint);
  cursor: pointer;
}
.wtabs span.on {
  background: var(--accent-tint);
  color: var(--accent);
  font-weight: 600;
}
.refbtn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-control);
  border: 1px solid var(--border-hairline);
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex: none;
}
.refbtn:hover:not(:disabled) {
  color: var(--accent);
  border-color: var(--accent);
}
.refbtn:disabled {
  opacity: 0.5;
  cursor: default;
}
/* 刷新中：图标旋转（disabled 半透明保留，动效指示进行中） */
.refbtn.spin {
  opacity: 1;
}
.refbtn.spin :deep(svg) {
  animation: refspin 0.9s linear infinite;
}
@keyframes refspin {
  to {
    transform: rotate(360deg);
  }
}
.gbar {
  height: 10px;
  background: var(--surface-2);
  border-radius: var(--radius-pill);
  overflow: hidden;
  margin: 10px 0 8px;
}
.gbar i {
  display: block;
  height: 100%;
  border-radius: var(--radius-pill);
  transition: width 0.4s ease;
}
.gfoot {
  display: flex;
  justify-content: space-between;
  font-size: 11.5px;
  color: var(--text-faint);
}
.mono {
  font-family: 'JetBrains Mono', Consolas, monospace;
}

/* 最近请求行 */
.row4 {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7.5px 0;
  border-bottom: 1px solid var(--surface-1);
  font-size: 12.5px;
}
.row4:hover {
  background: var(--surface-1);
}
.row4:last-child {
  border-bottom: none;
}
.row4 .t {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 46px;
  flex: none;
}
.row4 .pv {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 118px;
  flex: none;
}
.row4 .pv i {
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  flex: none;
}
.row4 .pv b {
  color: var(--text-strong);
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.row4 .m {
  color: var(--text-muted);
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.row4 .tok {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 44px;
  text-align: right;
  flex: none;
}
.row4 .st {
  font-size: 11px;
  font-weight: 600;
  flex: none;
}
.row4 .st.ok {
  color: var(--success);
}
.row4 .st.bad {
  color: var(--error);
}
.row4 .lat {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 52px;
  text-align: right;
  flex: none;
}

/* 供应商健康行 */
.hrow {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7.5px 0;
  border-bottom: 1px solid var(--surface-1);
  font-size: 12.5px;
  cursor: pointer;
}
.hrow:hover {
  background: var(--surface-1);
}
.hrow:last-child {
  border-bottom: none;
}
.hrow.off .hname {
  opacity: 0.55;
}
.hname {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 150px;
  flex: none;
  color: var(--text-strong);
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.hname i {
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  flex: none;
}
.hbar {
  flex: 1;
  min-width: 0;
}
.hmeta {
  font-size: 11.5px;
  flex: none;
  text-align: right;
}

/* ===== 响应式：窗口收窄时的降级顺序 =====
 * ≤1100px：KPI 四卡 → 2×2（今日 Token 与 Go 卡同行，占比条仍与 gbar 对齐）
 * ≤900px ：明细双栏 → 单列堆叠（最近请求在上，模型在下）
 * ≤700px ：标题与描述允许换行；Go 卡百分比/窗口 tab 允许折行；请求行隐藏 Token 次要列
 * ≤520px ：KPI → 单列 */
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
@media (max-width: 700px) {
  .ht {
    flex-wrap: wrap;
    row-gap: 4px;
  }
  .gomid {
    flex-wrap: wrap;
    row-gap: 8px;
  }
  .gomid .wtabs {
    margin-left: auto;
  }
  .gfoot {
    flex-wrap: wrap;
    gap: 4px 10px;
  }
  .row4 .tok {
    display: none;
  }
}
@media (max-width: 520px) {
  .kpis {
    grid-template-columns: 1fr;
  }
  .row4 .pv {
    width: 96px;
  }
  .row4 .t {
    width: 40px;
  }
}
</style>
