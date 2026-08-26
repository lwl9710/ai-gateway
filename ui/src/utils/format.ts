export function formatNumber(n: number): string {
  if (n >= 1e9) return (n / 1e9).toFixed(2) + 'B'
  if (n >= 1e6) return (n / 1e6).toFixed(2) + 'M'
  if (n >= 1e3) return (n / 1e3).toFixed(1) + 'K'
  return String(Math.round(n))
}

// 整数千分位（1,234,567）：formatNumber 的精确形态，供「点击查看具体数值」类切换。
export function formatNumberExact(n: number): string {
  return Math.round(n).toLocaleString('en-US')
}

// 距某个 Unix 秒时间点的剩余秒数（空值 / 已过期均返回 0）。
// 配合 useNow()/useCountdown() 的响应式 now 用，展示冷却 / 重置倒计时。
export function secsUntil(unixSec: number | null | undefined, nowSec: number = Math.floor(Date.now() / 1000)): number {
  if (!unixSec) return 0
  return Math.max(0, Math.ceil(unixSec - nowSec))
}

// 秒数倒计时 → "XdYh" / "XhYm" / "Xm"，与后端 usage::opencode::fmt_reset 同规则（负值钳 0）。
// 供订阅用量页 / 首页用量卡片复用。
export function fmtSeconds(sec: number): string {
  if (sec < 0) sec = 0
  const d = Math.floor(sec / 86400)
  const r = sec % 86400
  const h = Math.floor(r / 3600)
  const m = Math.floor((r % 3600) / 60)
  if (d > 0) return `${d}d${h}h`
  if (h > 0) return m > 0 ? `${h}h${m}m` : `${h}h`
  return `${m}m`
}

// 秒数倒计时 → 中文「天/时/分」格式，如 "01天02时30分" / "02时30分" / "30分"。
// 负值钳 0；省略前导 0 段，至少保留分钟段；每段两位补 0。供首页 Go 用量卡片左下方使用。
export function fmtSecondsZh(sec: number): string {
  if (sec < 0) sec = 0
  const d = Math.floor(sec / 86400)
  const r = sec % 86400
  const h = Math.floor(r / 3600)
  const m = Math.floor((r % 3600) / 60)
  const p = (x: number) => String(x).padStart(2, '0')
  const parts: string[] = []
  if (d > 0) parts.push(`${p(d)}天`)
  if (h > 0 || d > 0) parts.push(`${p(h)}时`)
  parts.push(`${p(m)}分`)
  return parts.join('')
}

export function formatUsd(n: number): string {
  if (Math.abs(n) >= 1) return '$' + n.toFixed(2)
  return '$' + n.toFixed(4)
}

// 聚合口径费用（KPI / 拓扑 / 密钥表等）：恒定两位小数（分位）。
// 单条请求的小额费用仍用 formatUsd 的四位精度。
export function formatUsdAgg(n: number): string {
  return '$' + n.toFixed(2)
}

export function formatMs(ms: number): string {
  if (ms >= 1000) return (ms / 1000).toFixed(2) + 's'
  return ms + 'ms'
}

export function formatTime(ts: number): string {
  const d = new Date(ts * 1000) // 后端 ts 为 Unix 秒
  const p = (x: number) => String(x).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`
}

// 相对时间（入参为 Unix 毫秒）
export function relativeTime(ts: number): string {
  const diff = Date.now() - ts
  if (diff < 60_000) return Math.floor(diff / 1000) + ' 秒前'
  if (diff < 3_600_000) return Math.floor(diff / 60_000) + ' 分钟前'
  if (diff < 86_400_000) return Math.floor(diff / 3_600_000) + ' 小时前'
  return Math.floor(diff / 86_400_000) + ' 天前'
}

// 后端 / API 层日志 ts 为 Unix 秒；统一在此换算成毫秒再算相对时间
export function relativeFromSeconds(ts: number): string {
  return relativeTime(ts * 1000)
}

// 增量百分比（入参为小数，如 0.12 表示 +12%），带方向箭头
export function formatDelta(ratio: number): string {
  const pct = Math.abs(ratio * 100)
  const arrow = ratio >= 0 ? '↑' : '↓'
  return `${arrow} ${pct.toFixed(1)}%`
}

export function formatPct(r: number): string {
  return (r * 100).toFixed(1) + '%'
}

export function formatDate(ts: number): string {
  const d = new Date(ts)
  const p = (x: number) => String(x).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`
}

export function formatBytes(n: number): string {
  if (n >= 1024 * 1024 * 1024) return (n / (1024 * 1024 * 1024)).toFixed(2) + ' GB'
  if (n >= 1024 * 1024) return (n / (1024 * 1024)).toFixed(2) + ' MB'
  if (n >= 1024) return (n / 1024).toFixed(1) + ' KB'
  return n + ' B'
}

// Unix 秒 → 本机时区 "HH:MM"，用量卡「HH:MM 更新」等轻量时间展示。
export function hhmm(ts: number): string {
  const d = new Date(ts * 1000)
  const p = (x: number) => String(x).padStart(2, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())}`
}

// 一条记录的总 token 数：输入 + 输出 + 缓存（写入+命中，字段缺省按 0）。
// 最近请求行（总览）与日志表（Logs）的 Token 列共用同一口径。
export function tokOf(l: {
  prompt_tokens: number
  completion_tokens: number
  cache_creation_tokens?: number
  cache_read_tokens?: number
}): number {
  return l.prompt_tokens + l.completion_tokens + (l.cache_creation_tokens ?? 0) + (l.cache_read_tokens ?? 0)
}
