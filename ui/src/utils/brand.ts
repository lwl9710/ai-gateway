// 品牌色映射：上游供应商 → 品牌色（与 design/icon.svg 的 OpenAI→Anthropic 渐变同源）
export const BRAND_COLORS: Record<string, string> = {
  OpenAI: '#10a37f',
  Anthropic: '#d97757',
  DeepSeek: '#4d6bfe',
}

// 网关 / 兜底强调色
export const ACCENT_COLOR = '#5b8def'

// 名称 → 稳定 uint32（FNV-1a）
function hashStr(s: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return h >>> 0
}

// 未知名称的算法配色：由名称哈希直接推导 HSL，零状态、跨启动/跨页面恒定。
// 色相取 360 全环；哈希高位再抖动饱和度/亮度（各一小段区间），两个名称需
// 三参数全等才会同色——等效色彩空间上万格，把「离散色板 + hash」按生日悖论
// 几乎必然撞色（6 名称 × 16 色板 ≈ 66%）的问题压到可忽略。
// 不做撞色避让注册表：注册表方案的结果依赖首见顺序，必须持久化才能跨启动
// 稳定（曾因此出现每次启动换色）；纯算法以绝对确定性优先。
function algorithmicColor(name: string): string {
  const h = hashStr(name)
  const hue = h % 360
  const sat = 58 + ((h >>> 16) % 16) // 58–73%
  const light = 50 + ((h >>> 8) % 12) // 50–61%，亮暗主题均可读
  return `hsl(${hue}, ${sat}%, ${light}%)`
}

// 按名称解析品牌色：精确命中 → 前缀命中 → 算法配色（确定性）
export function brandColor(name?: string | null): string {
  if (!name) return ACCENT_COLOR
  if (BRAND_COLORS[name]) return BRAND_COLORS[name]
  const key = Object.keys(BRAND_COLORS).find((k) => name.includes(k))
  if (key) return BRAND_COLORS[key]
  return algorithmicColor(name)
}
