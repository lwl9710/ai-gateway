// 订阅用量组的通用展示逻辑（订阅页卡片与总览 Go 用量卡共用）。
import type { UsageGroup } from '../api'
import { fmtSecondsZh } from './format'

// 组排序：5小时窗口（rolling/window_*）永远最前，周（weekly/period）其次，月最后。
// 不依赖快照存储顺序（旧缓存快照的顺序可能不同）。
export function usageGroupRank(g: UsageGroup): number {
  if (g.name === 'rolling' || g.name.startsWith('window_')) return 0
  if (g.name === 'weekly' || g.name === 'period') return 1
  if (g.name === 'monthly') return 2
  return 3
}

export function sortedUsageGroups(groups: UsageGroup[] | null | undefined): UsageGroup[] {
  return [...(groups ?? [])].sort((x, y) => usageGroupRank(x) - usageGroupRank(y))
}

// tab 短名：5小时/周/月；窗口按时长人性化（window_300m → 5小时）
export function usageTabLabel(g: UsageGroup): string {
  const short: Record<string, string> = { rolling: '5小时', weekly: '周', monthly: '月', period: '周' }
  if (short[g.name]) return short[g.name]
  const m = /^window_(\d+)([smhd])$/.exec(g.name)
  if (m) {
    const n = Number(m[1])
    if (m[2] === 'm' && n % 60 === 0) return `${n / 60}小时`
    const unit: Record<string, string> = { s: '秒', m: '分钟', h: '小时', d: '天' }
    return `${n}${unit[m[2]]}`
  }
  return g.label || g.name
}

// 百分比阈值配色（>=90 红 / >=80 黄 / 否则绿）
export function usagePctColor(p: number): string {
  return p >= 90 ? 'var(--error)' : p >= 80 ? 'var(--warning)' : 'var(--success)'
}

// 重置说明文案：订阅页窗口行与总览 UsageGauge 共用。
// 无重置时间时优先展示上游成句兜底原文 reset_text；无量且无活跃窗口 →「当前时段暂无调用」；
// 其余按「reset_in_sec 相对快照生成时刻」折算倒计时（updatedAt 为空回落当前时刻）。
export function usageResetText(
  g: UsageGroup,
  updatedAt: number | null | undefined,
  nowSec: number,
): string {
  if (g.reset_in_sec == null) {
    if (g.reset_text) return g.reset_text
    return g.percent === 0 ? '当前时段暂无调用' : '暂无重置时间'
  }
  const baseTs = updatedAt ?? nowSec
  return fmtSecondsZh(g.reset_in_sec - (nowSec - baseTs)) + ' 后重置'
}

// 窗口行标签（订阅页多行平铺用，比 tab 短名更完整）：rolling→5h、weekly→本周、monthly→本月
export function usageRowLabel(g: UsageGroup): string {
  const full: Record<string, string> = { rolling: '5h', weekly: '本周', monthly: '本月', period: '本周' }
  if (full[g.name]) return full[g.name]
  const m = /^window_(\d+)([smhd])$/.exec(g.name)
  if (m) {
    const n = Number(m[1])
    // 整小时窗压缩为「Nh」，其余保留数值+单位字母（如 90m）
    if (m[2] === 'm' && n % 60 === 0) return `${n / 60}h`
    return `${n}${m[2]}`
  }
  return g.label || g.name
}
