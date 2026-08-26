import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { UsageTotals, UsageDailyPoint, BreakdownRow } from '../api'

export type UsagePreset = 'today' | '7d' | '30d' | 'all' | 'custom'

// 本机零点对应的 epoch 秒（后端按 ts 比较 + localtime 分桶，同机时区一致）
function startOfLocalDay(ms: number): number {
  const d = new Date(ms)
  d.setHours(0, 0, 0, 0)
  return Math.floor(d.getTime() / 1000)
}

export const useUsageStore = defineStore('usage', () => {
  const totals = ref<UsageTotals | null>(null)
  const daily = ref<UsageDailyPoint[]>([])
  const byModel = ref<BreakdownRow[]>([])
  const byProvider = ref<BreakdownRow[]>([])
  const loading = ref(false)

  // ===== 筛选：预设 / 自定义区间 + 上游模型（多选）；作用于全部统计卡片 =====
  const preset = ref<UsagePreset>('today')
  /** 选中的上游模型；空数组 = 不限 */
  const model = ref<string[]>([])
  /** NDatePicker daterange 值（毫秒）；preset=custom 时生效 */
  const customRange = ref<[number, number] | null>(null)
  /** 模型筛选器选项（全量去重，不随筛选变化） */
  const models = ref<string[]>([])

  // 当前筛选对应的 ts 区间 [from, to)；null = 不限。预设的右端不设界（含进行中的今天）。
  function rangeOf(): { fromTs: number | null; toTs: number | null } {
    const now = Date.now()
    switch (preset.value) {
      case 'today':
        return { fromTs: startOfLocalDay(now), toTs: null }
      case '7d':
        return { fromTs: startOfLocalDay(now - 6 * 86400000), toTs: null }
      case '30d':
        return { fromTs: startOfLocalDay(now - 29 * 86400000), toTs: null }
      case 'custom': {
        const r = customRange.value
        if (!r) return { fromTs: null, toTs: null }
        return { fromTs: startOfLocalDay(r[0]), toTs: startOfLocalDay(r[1]) + 86400 }
      }
      case 'all':
        return { fromTs: null, toTs: null }
    }
  }

  async function load() {
    loading.value = true
    try {
      const { fromTs, toTs } = rangeOf()
      const models = model.value.length ? model.value : null
      const f = { models, fromTs, toTs }
      // 「今日」的环比（今日 vs 昨日）需要昨日桶：daily 查询起点向前扩一天，
      // 趋势图因此显示昨日+今日两点，deltaOf 取末两点即环比
      const dailyFrom = preset.value === 'today' && fromTs != null ? fromTs - 86400 : fromTs
      ;[totals.value, daily.value, byModel.value, byProvider.value] = await Promise.all([
        api.usageTotals(f),
        api.usageDaily({ models, fromTs: dailyFrom, toTs }),
        api.usageByModel(f),
        api.usageByProvider(f),
      ])
    } finally {
      loading.value = false
    }
  }

  async function setFilter(f: {
    preset?: UsagePreset
    model?: string[]
    customRange?: [number, number] | null
  }) {
    if (f.preset !== undefined) preset.value = f.preset
    if (f.model !== undefined) model.value = f.model
    if (f.customRange !== undefined) customRange.value = f.customRange
    await load()
  }

  async function loadModels() {
    models.value = await api.usageModels()
  }

  return {
    totals, daily, byModel, byProvider, loading,
    preset, model, customRange, models,
    load, setFilter, loadModels,
  }
})
