// 订阅平台元信息：订阅页（表单选项/标签/凭据文案）与总览卡（平台切换器）共用，
// 新增平台只需在此登记一处。
import type { SubscriptionPlatform } from '../api'

export interface PlatformMeta {
  value: SubscriptionPlatform
  label: string
  /** NTag 配色（与既有 info/warning 语义一致：仅作区分，无好坏含义） */
  tagType: 'info' | 'warning' | 'success'
}

export const SUBSCRIPTION_PLATFORMS: PlatformMeta[] = [
  { value: 'opencode', label: 'OpenCode Go', tagType: 'info' },
  { value: 'kimi', label: 'Kimi', tagType: 'warning' },
  { value: 'volcengine', label: '火山方舟', tagType: 'success' },
]

export function platformLabel(v: string): string {
  return SUBSCRIPTION_PLATFORMS.find((p) => p.value === v)?.label ?? v
}

export function platformTagType(v: string): 'info' | 'warning' | 'success' {
  return SUBSCRIPTION_PLATFORMS.find((p) => p.value === v)?.tagType ?? 'info'
}

// 协议选项：供应商/路由表单（带「格式」后缀，强调 API 方言）与日志筛选（短名）各有文案习惯。
export const protocolFormOptions = [
  { label: 'OpenAI 格式', value: 'openai' },
  { label: 'Anthropic 格式', value: 'anthropic' },
]

export const protocolFilterOptions = [
  { label: 'OpenAI', value: 'openai' },
  { label: 'Anthropic', value: 'anthropic' },
]
