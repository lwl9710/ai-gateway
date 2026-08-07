// 前端 API 层：在 Tauri 内调用真实后端命令；独立 Vite 下回退到 mock（便于预览）。
import { invoke as tauriInvoke } from '@tauri-apps/api/core'
import * as mock from '../mock/data'

export const isTauri = '__TAURI_INTERNALS__' in window

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return tauriInvoke<T>(cmd, args)
}

// ===== 类型（对齐 Rust serde 输出，snake_case）=====
export interface Provider {
  id: string
  name: string
  protocol: string
  base_url: string
  enabled: boolean
  active_keys: number
  cooldown_keys: number
  disabled_keys: number
  cooldown_until: number | null
}
export interface GatewayKey {
  id: string
  name: string
  prefix: string
  enabled: boolean
  created_at: number
  requests: number
  tokens: number
  cost_usd: number
}
export interface RouteTarget {
  provider_id: string
  provider_name: string
  model: string
  weight: number
  position: number
}
export interface RouteRule {
  id: string
  alias: string
  strategy: string
  enabled: boolean
  targets: RouteTarget[]
}
export interface LogEntry {
  id: string
  ts: number
  gateway_key_id: string | null
  provider_name: string | null
  provider_protocol: string | null
  model: string | null
  protocol: string | null
  prompt_tokens: number
  completion_tokens: number
  cost_usd: number
  latency_ms: number
  status: number
  success: boolean
  stream: boolean
  error: string | null
}
export interface LogPage {
  list: LogEntry[]
  total: number
  page: number
  page_size: number
}
export interface UsageTotals {
  requests: number
  tokens: number
  cost_usd: number
  success_count: number
}
export interface UsageDailyPoint {
  day: string
  requests: number
  tokens: number
  cost_usd: number
}
export interface BreakdownRow {
  label: string
  requests: number
  tokens: number
  cost_usd: number
}
export interface Settings {
  listen_host: string
  port: number
  log_body: boolean
  log_retention_days: number
}

// ===== API =====
export async function listProviders(): Promise<Provider[]> {
  if (isTauri) return call<Provider[]>('list_providers')
  return mock.providers.map((p) => {
    const cool = p.keys.filter((k) => k.status === 'cooldown' && k.cooldownUntil).map((k) => Math.floor((k.cooldownUntil as number) / 1000))
    return {
      id: p.id, name: p.name, protocol: p.protocol, base_url: p.baseUrl, enabled: p.enabled,
      active_keys: p.keys.filter((k) => k.status === 'active').length,
      cooldown_keys: p.keys.filter((k) => k.status === 'cooldown').length,
      disabled_keys: p.keys.filter((k) => k.status === 'disabled').length,
      cooldown_until: cool.length ? Math.min(...cool) : null,
    }
  })
}
export async function setProviderKey(providerId: string, plaintext: string): Promise<void> {
  if (isTauri) return call('set_provider_key', { providerId, plaintext })
}
export async function reactivateKeys(providerId: string): Promise<void> {
  if (isTauri) return call('reactivate_provider_keys', { providerId })
}
export async function listGatewayKeys(): Promise<GatewayKey[]> {
  if (isTauri) return call<GatewayKey[]>('list_gateway_keys')
  return mock.gatewayKeys.map((k) => ({
    id: k.id, name: k.name, prefix: k.key.slice(0, 7), enabled: k.enabled, created_at: Math.floor(k.createdAt / 1000),
    requests: k.usageToday.requests, tokens: k.usageToday.tokens, cost_usd: k.usageToday.costUsd,
  }))
}
export async function createGatewayKey(name: string): Promise<string> {
  if (isTauri) return call<string>('create_gateway_key', { name })
  return 'gw-mock' + Math.random().toString(36).slice(2, 12)
}
export async function setGatewayKeyEnabled(id: string, enabled: boolean): Promise<void> {
  if (isTauri) return call('set_gateway_key_enabled', { id, enabled })
}
export async function deleteGatewayKey(id: string): Promise<void> {
  if (isTauri) return call('delete_gateway_key', { id })
}
export async function listRoutes(): Promise<RouteRule[]> {
  if (isTauri) return call<RouteRule[]>('list_routes')
  return mock.routeRules.map((r) => ({
    id: r.id, alias: r.alias, strategy: r.strategy, enabled: r.enabled,
    targets: r.targets.map((t, i) => ({
      provider_id: t.providerId, provider_name: t.providerName, model: t.model, weight: t.weight, position: i,
    })),
  }))
}
export async function listLogs(params: {
  page?: number
  page_size?: number
  protocol?: string | null
  success?: boolean | null
  search?: string
}): Promise<LogPage> {
  const page = params.page ?? 1
  const page_size = params.page_size ?? 50
  if (isTauri) {
    return call<LogPage>('list_logs', {
      page,
      page_size,
      protocol: params.protocol ?? null,
      success: params.success ?? null,
      search: params.search ?? '',
    })
  }
  // mock：自行筛选 + 分页
  let rows = mock.logs.map((l) => ({
    id: l.id, ts: Math.floor(l.time / 1000), gateway_key_id: null, provider_name: l.providerName,
    provider_protocol: l.providerName.includes('Anthropic') ? 'anthropic' : 'openai',
    model: l.model,
    protocol: l.clientProtocol, prompt_tokens: l.promptTokens, completion_tokens: l.completionTokens,
    cost_usd: l.costUsd, latency_ms: l.latencyMs, status: l.status, success: l.result === 'success', stream: l.stream,
    error: l.error ?? null,
  }))
  if (params.protocol) rows = rows.filter((r) => r.protocol === params.protocol)
  if (params.success === true) rows = rows.filter((r) => r.success)
  if (params.success === false) rows = rows.filter((r) => !r.success)
  if (params.search) {
    const q = params.search.toLowerCase()
    rows = rows.filter((r) => (r.model || '').toLowerCase().includes(q) || (r.provider_name || '').toLowerCase().includes(q))
  }
  const total = rows.length
  const list = rows.slice((page - 1) * page_size, page * page_size)
  return { list, total, page, page_size }
}
export async function clearLogs(): Promise<void> {
  if (isTauri) return call('clear_logs')
}
export async function clearExpiredLogs(): Promise<number> {
  if (isTauri) return call<number>('clear_expired_logs')
  return 0
}
export async function usageTotals(): Promise<UsageTotals> {
  if (isTauri) return call<UsageTotals>('usage_totals')
  const req = mock.gatewayKeys.reduce((s, k) => s + k.usageToday.requests, 0)
  const tok = mock.gatewayKeys.reduce((s, k) => s + k.usageToday.tokens, 0)
  const cost = mock.gatewayKeys.reduce((s, k) => s + k.usageToday.costUsd, 0)
  return { requests: req, tokens: tok, cost_usd: cost, success_count: Math.floor(req * 0.97) }
}
export async function usageDaily(days = 7): Promise<UsageDailyPoint[]> {
  if (isTauri) return call<UsageDailyPoint[]>('usage_daily', { days })
  return mock.usageTrend.map((p) => ({ day: p.label, requests: p.requests, tokens: p.tokens, cost_usd: p.costUsd }))
}
function breakdown(by: (l: typeof mock.logs[number]) => string): BreakdownRow[] {
  const m: Record<string, number> = {}
  mock.logs.forEach((l) => (m[by(l)] = (m[by(l)] || 0) + 1))
  return Object.entries(m)
    .map(([label, requests]) => ({ label, requests, tokens: requests * 1500, cost_usd: requests * 0.01 }))
    .sort((a, b) => b.requests - a.requests)
}
export async function usageByModel(): Promise<BreakdownRow[]> {
  if (isTauri) return call<BreakdownRow[]>('usage_by_model')
  return breakdown((l) => l.model)
}
export async function usageByProvider(): Promise<BreakdownRow[]> {
  if (isTauri) return call<BreakdownRow[]>('usage_by_provider')
  return breakdown((l) => l.providerName)
}
export async function getSettings(): Promise<Settings> {
  if (isTauri) return call<Settings>('get_settings')
  return { listen_host: '127.0.0.1', port: 8787, log_body: false, log_retention_days: 14 }
}
export async function updateSettings(s: Settings): Promise<void> {
  if (isTauri)
    return call('update_settings', {
      listenHost: s.listen_host, port: s.port, logBody: s.log_body, logRetentionDays: s.log_retention_days,
    })
}
export async function exportConfig(): Promise<unknown> {
  if (isTauri) return call('export_config')
  return { version: 1, providers: [], routes: [], settings: await getSettings(), pricing: [] }
}
export async function importConfig(config: string): Promise<void> {
  if (isTauri) return call('import_config', { config })
}
export async function createProvider(name: string, protocol: string, baseUrl: string): Promise<void> {
  if (isTauri) return call('create_provider', { name, protocol, baseUrl })
}
export async function updateProvider(
  id: string,
  name: string,
  protocol: string,
  baseUrl: string,
  weight: number,
  timeoutMs: number,
): Promise<void> {
  if (isTauri) return call('update_provider', { id, name, protocol, baseUrl, weight, timeoutMs })
}
export async function setProviderEnabled(id: string, enabled: boolean): Promise<void> {
  if (isTauri) return call('set_provider_enabled', { id, enabled })
}
export async function deleteProvider(id: string): Promise<void> {
  if (isTauri) return call('delete_provider', { id })
}
export interface RouteTargetInput {
  provider_id: string
  model: string
  weight: number
}
export async function createRoute(alias: string, strategy: string, targets: RouteTargetInput[]): Promise<void> {
  if (isTauri) return call('create_route', { alias, strategy, targets })
}
export async function updateRoute(
  id: string,
  alias: string,
  strategy: string,
  enabled: boolean,
  targets: RouteTargetInput[],
): Promise<void> {
  if (isTauri) return call('update_route', { id, alias, strategy, enabled, targets })
}
export async function deleteRoute(id: string): Promise<void> {
  if (isTauri) return call('delete_route', { id })
}
