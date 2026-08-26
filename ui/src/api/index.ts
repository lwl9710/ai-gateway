// 前端 API 门面：Tauri 内调用真实后端命令；独立 Vite 下回退到 mock（便于预览）。
// 类型统一放 ./types，传输层在 ./client，预览数据源在 ./mock。
import { call, isTauri } from './client'
import type * as MockModule from './mock'

// mock 仅服务独立 Vite 预览（非 Tauri 环境），且只在 DEV 构建按需动态加载：
// 静态 import 会让 600 行假数据必定进入生产包；生产包被单独托管（检测不到
// Tauri）时明确报错，而不是静默展示假 KPI / 假日志。
let mockMod: typeof MockModule | null = null
async function withMock<T>(fn: (m: typeof MockModule) => T | Promise<T>): Promise<T> {
  if (!import.meta.env.DEV) {
    throw new Error('当前未运行在 Tauri 环境且非开发模式，API 不可用')
  }
  mockMod ??= await import('./mock')
  return fn(mockMod)
}
import type {
  Provider,
  ProviderKey,
  GatewayKey,
  Environment,
  RouteRule,
  LogPage,
  LogFilesInfo,
  ClearResult,
  DataFilesInfo,
  UsageTotals,
  UsageDailyPoint,
  BreakdownRow,
  UsageFilter,
  Settings,
  SubscriptionAccount,
  SubscriptionUsageResult,
  RouteTargetInput,
} from './types'

export { isTauri, isMac } from './client'
export type * from './types'

// ===== 供应商与密钥池 =====
export function listProviders(): Promise<Provider[]> {
  return isTauri ? call<Provider[]>('list_providers') : withMock(m => m.listProviders())
}
export function reactivateKeys(providerId: string): Promise<void> {
  return isTauri ? call('reactivate_provider_keys', { providerId }) : withMock(m => m.reactivateKeys(providerId))
}
export function listProviderKeys(providerId: string): Promise<ProviderKey[]> {
  return isTauri ? call<ProviderKey[]>('list_provider_keys', { providerId }) : withMock(m => m.listProviderKeys(providerId))
}
export function addProviderKey(providerId: string, label: string, plaintext: string): Promise<string> {
  return isTauri ? call<string>('add_provider_key', { providerId, label, plaintext }) : withMock(m => m.addProviderKey())
}
export function deleteProviderKey(id: string): Promise<void> {
  return isTauri ? call('delete_provider_key', { keyId: id }) : withMock(m => m.deleteProviderKey(id))
}
export function disableProviderKey(id: string): Promise<void> {
  return isTauri ? call('disable_provider_key', { keyId: id }) : withMock(m => m.disableProviderKey(id))
}
export function enableProviderKey(id: string): Promise<void> {
  return isTauri ? call('enable_provider_key', { keyId: id }) : withMock(m => m.enableProviderKey(id))
}
export function fetchProviderModels(providerId: string): Promise<string[]> {
  return isTauri ? call<string[]>('fetch_provider_models', { providerId }) : withMock(m => m.fetchProviderModels(providerId))
}
export function createProvider(name: string, protocol: string, baseUrl: string, environmentId: string | null): Promise<void> {
  return isTauri
    ? call('create_provider', { name, protocol, baseUrl, environmentId })
    : withMock(m => m.createProvider(name, protocol, baseUrl, environmentId))
}
export function updateProvider(
  id: string,
  name: string,
  protocol: string,
  baseUrl: string,
  weight: number,
  timeoutMs: number,
  environmentId: string | null,
): Promise<void> {
  return isTauri
    ? call('update_provider', { id, name, protocol, baseUrl, weight, timeoutMs, environmentId })
    : withMock(m => m.updateProvider(id, name, protocol, baseUrl, weight, timeoutMs, environmentId))
}
export function setProviderEnabled(id: string, enabled: boolean): Promise<void> {
  return isTauri ? call('set_provider_enabled', { id, enabled }) : withMock(m => m.setProviderEnabled(id, enabled))
}
export function deleteProvider(id: string): Promise<void> {
  return isTauri ? call('delete_provider', { id }) : withMock(m => m.deleteProvider(id))
}

// ===== 环境 =====
export function listEnvironments(): Promise<Environment[]> {
  return isTauri ? call<Environment[]>('list_environments') : withMock(m => m.listEnvironments())
}
export function createEnvironment(name: string, headers: Record<string, string>): Promise<string> {
  return isTauri ? call<string>('create_environment', { name, headers }) : withMock(m => m.createEnvironment(name, headers))
}
export function updateEnvironment(id: string, name: string, headers: Record<string, string>): Promise<void> {
  return isTauri ? call('update_environment', { id, name, headers }) : withMock(m => m.updateEnvironment(id, name, headers))
}
export function deleteEnvironment(id: string): Promise<void> {
  return isTauri ? call('delete_environment', { id }) : withMock(m => m.deleteEnvironment(id))
}

// ===== 网关密钥 =====
export function listGatewayKeys(): Promise<GatewayKey[]> {
  return isTauri ? call<GatewayKey[]>('list_gateway_keys') : withMock(m => m.listGatewayKeys())
}
export function createGatewayKey(name: string): Promise<string> {
  return isTauri ? call<string>('create_gateway_key', { name }) : withMock(m => m.createGatewayKey())
}
export function setGatewayKeyEnabled(id: string, enabled: boolean): Promise<void> {
  return isTauri ? call('set_gateway_key_enabled', { id, enabled }) : withMock(m => m.setGatewayKeyEnabled(id, enabled))
}
export function deleteGatewayKey(id: string): Promise<void> {
  return isTauri ? call('delete_gateway_key', { id }) : withMock(m => m.deleteGatewayKey(id))
}

// ===== 模型路由 =====
export function listRoutes(): Promise<RouteRule[]> {
  return isTauri ? call<RouteRule[]>('list_routes') : withMock(m => m.listRoutes())
}
export function createRoute(alias: string, strategy: string, targets: RouteTargetInput[]): Promise<void> {
  return isTauri ? call('create_route', { alias, strategy, targets }) : withMock(m => m.createRoute(alias, strategy, targets))
}
export function updateRoute(
  id: string,
  alias: string,
  strategy: string,
  enabled: boolean,
  targets: RouteTargetInput[],
): Promise<void> {
  return isTauri
    ? call('update_route', { id, alias, strategy, enabled, targets })
    : withMock(m => m.updateRoute(id, alias, strategy, enabled, targets))
}
export function deleteRoute(id: string): Promise<void> {
  return isTauri ? call('delete_route', { id }) : withMock(m => m.deleteRoute(id))
}

// ===== 请求日志 =====
export function listLogs(params: {
  page?: number
  pageSize?: number
  protocol?: string | null
  success?: boolean | null
  search?: string
}): Promise<LogPage> {
  return isTauri
    ? call<LogPage>('list_logs', {
        page: params.page ?? 1,
        pageSize: params.pageSize ?? 50,
        protocol: params.protocol ?? null,
        success: params.success ?? null,
        search: params.search ?? '',
      })
    : withMock(m => m.listLogs(params))
}
export function clearLogs(): Promise<void> {
  return isTauri ? call('clear_logs') : withMock(m => m.clearLogs())
}
export function clearExpiredLogs(): Promise<number> {
  return isTauri ? call<number>('clear_expired_logs') : withMock(m => m.clearExpiredLogs())
}

// ===== 文件与维护 =====
export function listLogFiles(): Promise<LogFilesInfo> {
  return isTauri ? call<LogFilesInfo>('list_log_files') : withMock(m => m.listLogFiles())
}
export function clearLogFiles(mode: 'expired' | 'all'): Promise<ClearResult> {
  return isTauri ? call<ClearResult>('clear_log_files', { mode }) : withMock(m => m.clearLogFiles())
}
export function dataFilesInfo(): Promise<DataFilesInfo> {
  return isTauri ? call<DataFilesInfo>('data_files_info') : withMock(m => m.dataFilesInfo())
}
export function openDir(path: string): Promise<void> {
  return isTauri ? call('open_dir', { path }) : withMock(m => m.openDir(path))
}
export function revealPath(path: string): Promise<void> {
  return isTauri ? call('reveal_path', { path }) : withMock(m => m.revealPath(path))
}
export function backupDb(): Promise<string> {
  return isTauri ? call<string>('backup_db') : withMock(m => m.backupDb())
}
export function vacuumDb(): Promise<void> {
  return isTauri ? call('vacuum_db') : withMock(m => m.vacuumDb())
}
export function resetAllData(): Promise<void> {
  return isTauri ? call('reset_all_data') : withMock(m => m.resetAllData())
}

// ===== 用量统计 =====
// 后端 command 参数为 camelCase（Rust from_ts ← fromTs）；缺省/null = 不过滤
function usageArgs(f: UsageFilter) {
  return { models: f.models?.length ? f.models : null, fromTs: f.fromTs ?? null, toTs: f.toTs ?? null }
}
export function usageTotals(f: UsageFilter = {}): Promise<UsageTotals> {
  return isTauri ? call<UsageTotals>('usage_totals', usageArgs(f)) : withMock(m => m.usageTotals(f))
}
export function usageDaily(f: UsageFilter = {}): Promise<UsageDailyPoint[]> {
  return isTauri ? call<UsageDailyPoint[]>('usage_daily', usageArgs(f)) : withMock(m => m.usageDaily(f))
}
export function usageByModel(f: UsageFilter = {}): Promise<BreakdownRow[]> {
  return isTauri ? call<BreakdownRow[]>('usage_by_model', usageArgs(f)) : withMock(m => m.usageByModel(f))
}
export function usageByProvider(f: UsageFilter = {}): Promise<BreakdownRow[]> {
  return isTauri ? call<BreakdownRow[]>('usage_by_provider', usageArgs(f)) : withMock(m => m.usageByProvider(f))
}
export function usageModels(): Promise<string[]> {
  return isTauri ? call<string[]>('usage_models') : withMock(m => m.usageModels())
}

// ===== 设置与网关控制 =====
export function getSettings(): Promise<Settings> {
  return isTauri ? call<Settings>('get_settings') : withMock(m => m.getSettings())
}
export function updateSettings(s: Settings): Promise<void> {
  // 后端命令参数为 camelCase
  return isTauri
    ? call('update_settings', {
        listenHost: s.listen_host, port: s.port, logBody: s.log_body, logRetentionDays: s.log_retention_days,
        keyCooldownEnabled: s.key_cooldown_enabled, logToFile: s.log_to_file,
        retryMax: s.retry_max, retryBaseMs: s.retry_base_ms, healthCheckIntervalSecs: s.health_check_interval_secs,
      })
    : withMock(m => m.updateSettings(s))
}
export function restartGateway(): Promise<string> {
  return isTauri ? call<string>('restart_gateway') : withMock(m => m.restartGateway())
}
// 头部状态灯探活：Rust 侧 reqwest 探 /health（绕开 webview CORS）。预览模式恒 false。
export function checkGatewayHealth(): Promise<boolean> {
  return isTauri ? call<boolean>('check_gateway_health') : withMock(m => m.checkGatewayHealth())
}
export function exportConfig(): Promise<unknown> {
  return isTauri ? call('export_config') : withMock(m => m.exportConfig())
}
export function importConfig(config: string): Promise<void> {
  return isTauri ? call('import_config', { config }) : withMock(m => m.importConfig(config))
}

// ===== 订阅用量（多平台统一：opencode / kimi）=====
export function listSubscriptionAccounts(): Promise<SubscriptionAccount[]> {
  return isTauri ? call<SubscriptionAccount[]>('list_subscription_accounts') : withMock(m => m.listSubscriptionAccounts())
}
export function addSubscriptionAccount(
  platform: string,
  label: string,
  credential: string,
  meta: Record<string, string>,
  isDefault: boolean,
): Promise<string> {
  return isTauri
    ? call<string>('add_subscription_account', { platform, label, credential, meta, isDefault })
    : withMock(m => m.addSubscriptionAccount())
}
export function updateSubscriptionAccount(
  id: string,
  label: string,
  credential: string | null,
  meta: Record<string, string>,
  isDefault: boolean,
): Promise<void> {
  return isTauri
    ? call('update_subscription_account', { id, label, credential, meta, isDefault })
    : withMock(m => m.updateSubscriptionAccount(id, label, credential, meta, isDefault))
}
export function deleteSubscriptionAccount(id: string): Promise<void> {
  return isTauri ? call('delete_subscription_account', { id }) : withMock(m => m.deleteSubscriptionAccount(id))
}
export function setDefaultSubscriptionAccount(id: string): Promise<void> {
  return isTauri ? call('set_default_subscription_account', { id }) : withMock(m => m.setDefaultSubscriptionAccount(id))
}
export function querySubscriptionUsage(accountId: string): Promise<SubscriptionUsageResult> {
  return isTauri ? call<SubscriptionUsageResult>('query_subscription_usage', { accountId }) : withMock(m => m.querySubscriptionUsage(accountId))
}
