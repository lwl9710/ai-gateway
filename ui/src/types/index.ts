// 领域类型定义（与未来 Rust core 的 DTO 对齐）

export type Protocol = 'openai' | 'anthropic'

export type KeyStatus = 'active' | 'cooldown' | 'disabled'

export type RequestResult = 'success' | 'error' | 'rate_limited'

export type ProviderStatus = 'online' | 'degraded' | 'offline'

export interface ProviderKey {
  id: string
  label: string
  masked: string // 如 sk-proj-***abc
  status: KeyStatus
  cooldownUntil?: number
  usageCount: number
  lastUsedAt?: number
}

export interface Provider {
  id: string
  name: string
  protocol: Protocol
  baseUrl: string
  enabled: boolean
  keys: ProviderKey[]
  timeoutMs: number
  weight: number
  latencyMs: number // 最近平均延迟（展示用）
  status: ProviderStatus
  successRate: number // 0~1
}

export interface GatewayKey {
  id: string
  name: string
  key: string // gw-xxxx
  enabled: boolean
  allowedModels: string[]
  allowedProviders: string[]
  rpmLimit: number
  dailyLimitUsd: number
  expiresAt?: number
  createdAt: number
  usageToday: { requests: number; tokens: number; costUsd: number }
}

export interface RouteTarget {
  providerId: string
  providerName: string
  model: string
  weight: number
}

export type RouteStrategy = 'weighted' | 'round-robin' | 'fallback'

export interface RouteRule {
  id: string
  alias: string // 客户端使用的模型名
  targets: RouteTarget[]
  strategy: RouteStrategy
  enabled: boolean
  requestsToday: number
}

export interface LogEntry {
  id: string
  time: number
  gatewayKeyName: string
  gatewayKeyMasked: string
  clientProtocol: Protocol
  providerId: string
  providerName: string
  model: string
  status: number // HTTP 状态码
  result: RequestResult
  latencyMs: number
  promptTokens: number
  completionTokens: number
  costUsd: number
  stream: boolean
  error?: string
}

export interface ModelPricing {
  model: string
  inputPer1k: number
  outputPer1k: number
}

export interface AppSettings {
  listenHost: string
  port: number
  logBody: boolean
  logRetentionDays: number
  concurrencyPerProvider: number
}

export interface UsagePoint {
  label: string // 日期/小时标签
  requests: number
  tokens: number
  costUsd: number
}
