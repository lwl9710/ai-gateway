// 前端 API 门面：Tauri 内调用真实后端命令；独立 Vite 下回退到 mock（便于预览）。
// 类型统一放 ./types，传输层在 ./client，预览数据源在 ./mock。
import { call, isTauri } from './client'
import * as mock from './mock'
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
  Settings,
  OcAccount,
  OcUsageResult,
  RouteTargetInput,
} from './types'

export { isTauri, isMac } from './client'
export type * from './types'

// ===== 供应商与密钥池 =====
export function listProviders(): Promise<Provider[]> {
  return isTauri ? call<Provider[]>('list_providers') : mock.listProviders()
}
export function reactivateKeys(providerId: string): Promise<void> {
  return isTauri ? call('reactivate_provider_keys', { providerId }) : mock.reactivateKeys(providerId)
}
export function listProviderKeys(providerId: string): Promise<ProviderKey[]> {
  return isTauri ? call<ProviderKey[]>('list_provider_keys', { providerId }) : mock.listProviderKeys(providerId)
}
export function addProviderKey(providerId: string, label: string, plaintext: string): Promise<string> {
  return isTauri ? call<string>('add_provider_key', { providerId, label, plaintext }) : mock.addProviderKey()
}
export function deleteProviderKey(id: string): Promise<void> {
  return isTauri ? call('delete_provider_key', { keyId: id }) : mock.deleteProviderKey(id)
}
export function disableProviderKey(id: string): Promise<void> {
  return isTauri ? call('disable_provider_key', { keyId: id }) : mock.disableProviderKey(id)
}
export function enableProviderKey(id: string): Promise<void> {
  return isTauri ? call('enable_provider_key', { keyId: id }) : mock.enableProviderKey(id)
}
export function createProvider(name: string, protocol: string, baseUrl: string, environmentId: string | null): Promise<void> {
  return isTauri
    ? call('create_provider', { name, protocol, baseUrl, environmentId })
    : mock.createProvider(name, protocol, baseUrl, environmentId)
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
    : mock.updateProvider(id, name, protocol, baseUrl, weight, timeoutMs, environmentId)
}
export function setProviderEnabled(id: string, enabled: boolean): Promise<void> {
  return isTauri ? call('set_provider_enabled', { id, enabled }) : mock.setProviderEnabled(id, enabled)
}
export function deleteProvider(id: string): Promise<void> {
  return isTauri ? call('delete_provider', { id }) : mock.deleteProvider(id)
}

// ===== 环境 =====
export function listEnvironments(): Promise<Environment[]> {
  return isTauri ? call<Environment[]>('list_environments') : mock.listEnvironments()
}
export function createEnvironment(name: string, headers: Record<string, string>): Promise<string> {
  return isTauri ? call<string>('create_environment', { name, headers }) : mock.createEnvironment(name, headers)
}
export function updateEnvironment(id: string, name: string, headers: Record<string, string>): Promise<void> {
  return isTauri ? call('update_environment', { id, name, headers }) : mock.updateEnvironment(id, name, headers)
}
export function deleteEnvironment(id: string): Promise<void> {
  return isTauri ? call('delete_environment', { id }) : mock.deleteEnvironment(id)
}

// ===== 网关密钥 =====
export function listGatewayKeys(): Promise<GatewayKey[]> {
  return isTauri ? call<GatewayKey[]>('list_gateway_keys') : mock.listGatewayKeys()
}
export function createGatewayKey(name: string): Promise<string> {
  return isTauri ? call<string>('create_gateway_key', { name }) : mock.createGatewayKey()
}
export function setGatewayKeyEnabled(id: string, enabled: boolean): Promise<void> {
  return isTauri ? call('set_gateway_key_enabled', { id, enabled }) : mock.setGatewayKeyEnabled(id, enabled)
}
export function deleteGatewayKey(id: string): Promise<void> {
  return isTauri ? call('delete_gateway_key', { id }) : mock.deleteGatewayKey(id)
}

// ===== 模型路由 =====
export function listRoutes(): Promise<RouteRule[]> {
  return isTauri ? call<RouteRule[]>('list_routes') : mock.listRoutes()
}
export function createRoute(alias: string, strategy: string, targets: RouteTargetInput[]): Promise<void> {
  return isTauri ? call('create_route', { alias, strategy, targets }) : mock.createRoute(alias, strategy, targets)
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
    : mock.updateRoute(id, alias, strategy, enabled, targets)
}
export function deleteRoute(id: string): Promise<void> {
  return isTauri ? call('delete_route', { id }) : mock.deleteRoute(id)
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
    : mock.listLogs(params)
}
export function clearLogs(): Promise<void> {
  return isTauri ? call('clear_logs') : mock.clearLogs()
}
export function clearExpiredLogs(): Promise<number> {
  return isTauri ? call<number>('clear_expired_logs') : mock.clearExpiredLogs()
}

// ===== 文件与维护 =====
export function listLogFiles(): Promise<LogFilesInfo> {
  return isTauri ? call<LogFilesInfo>('list_log_files') : mock.listLogFiles()
}
export function clearLogFiles(mode: 'expired' | 'all'): Promise<ClearResult> {
  return isTauri ? call<ClearResult>('clear_log_files', { mode }) : mock.clearLogFiles()
}
export function dataFilesInfo(): Promise<DataFilesInfo> {
  return isTauri ? call<DataFilesInfo>('data_files_info') : mock.dataFilesInfo()
}
export function openDir(path: string): Promise<void> {
  return isTauri ? call('open_dir', { path }) : mock.openDir(path)
}
export function revealPath(path: string): Promise<void> {
  return isTauri ? call('reveal_path', { path }) : mock.revealPath(path)
}
export function backupDb(): Promise<string> {
  return isTauri ? call<string>('backup_db') : mock.backupDb()
}
export function vacuumDb(): Promise<void> {
  return isTauri ? call('vacuum_db') : mock.vacuumDb()
}
export function resetAllData(): Promise<void> {
  return isTauri ? call('reset_all_data') : mock.resetAllData()
}

// ===== 用量统计 =====
export function usageTotals(): Promise<UsageTotals> {
  return isTauri ? call<UsageTotals>('usage_totals') : mock.usageTotals()
}
export function usageDaily(days = 7): Promise<UsageDailyPoint[]> {
  return isTauri ? call<UsageDailyPoint[]>('usage_daily', { days }) : mock.usageDaily(days)
}
export function usageByModel(): Promise<BreakdownRow[]> {
  return isTauri ? call<BreakdownRow[]>('usage_by_model') : mock.usageByModel()
}
export function usageByProvider(): Promise<BreakdownRow[]> {
  return isTauri ? call<BreakdownRow[]>('usage_by_provider') : mock.usageByProvider()
}

// ===== 设置与网关控制 =====
export function getSettings(): Promise<Settings> {
  return isTauri ? call<Settings>('get_settings') : mock.getSettings()
}
export function updateSettings(s: Settings): Promise<void> {
  // 后端命令参数为 camelCase
  return isTauri
    ? call('update_settings', {
        listenHost: s.listen_host, port: s.port, logBody: s.log_body, logRetentionDays: s.log_retention_days,
        keyCooldownEnabled: s.key_cooldown_enabled, logToFile: s.log_to_file,
        retryMax: s.retry_max, retryBaseMs: s.retry_base_ms, healthCheckIntervalSecs: s.health_check_interval_secs,
      })
    : mock.updateSettings(s)
}
export function restartGateway(): Promise<string> {
  return isTauri ? call<string>('restart_gateway') : mock.restartGateway()
}
// 头部状态灯探活：Rust 侧 reqwest 探 /health（绕开 webview CORS）。预览模式恒 false。
export function checkGatewayHealth(): Promise<boolean> {
  return isTauri ? call<boolean>('check_gateway_health') : mock.checkGatewayHealth()
}
export function exportConfig(): Promise<unknown> {
  return isTauri ? call('export_config') : mock.exportConfig()
}
export function importConfig(config: string): Promise<void> {
  return isTauri ? call('import_config', { config }) : mock.importConfig(config)
}

// ===== OpenCode Go 订阅用量 =====
export function listOcAccounts(): Promise<OcAccount[]> {
  return isTauri ? call<OcAccount[]>('list_oc_accounts') : mock.listOcAccounts()
}
export function addOcAccount(
  label: string,
  authCookie: string,
  workspaceId: string,
  isDefault: boolean,
): Promise<string> {
  return isTauri
    ? call<string>('add_oc_account', { label, authCookie, workspaceId, isDefault })
    : mock.addOcAccount()
}
export function updateOcAccount(
  id: string,
  label: string,
  authCookie: string | null,
  workspaceId: string,
  isDefault: boolean,
): Promise<void> {
  return isTauri
    ? call('update_oc_account', { id, label, authCookie, workspaceId, isDefault })
    : mock.updateOcAccount(id, label, authCookie, workspaceId, isDefault)
}
export function deleteOcAccount(id: string): Promise<void> {
  return isTauri ? call('delete_oc_account', { id }) : mock.deleteOcAccount(id)
}
export function setDefaultOcAccount(id: string): Promise<void> {
  return isTauri ? call('set_default_oc_account', { id }) : mock.setDefaultOcAccount(id)
}
export function queryOcUsage(accountId: string): Promise<OcUsageResult> {
  return isTauri ? call<OcUsageResult>('query_oc_usage', { accountId }) : mock.queryOcUsage(accountId)
}
