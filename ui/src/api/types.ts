// 与 Rust serde 输出对齐的 snake_case 类型 —— 全前端唯一一套领域类型。
// （历史上另有 src/types 的 camelCase 类型仅供 mock 使用，已合并删除。）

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
  weight: number
  timeout_ms: number
  /** 出站请求头环境引用（null = 不套用环境） */
  environment_id: string | null
  /** 环境名（卡片展示用；未挂载为 null） */
  environment_name: string | null
}
/** 出站请求头环境：命名的自定义 HTTP 头集合，按供应商套用 */
export interface Environment {
  id: string
  name: string
  headers: Record<string, string>
  created_at: number
  /** 引用该环境的供应商数 */
  usage_count: number
}
export interface ProviderKey {
  id: string
  label: string
  status: string
  usage_count: number
  created_at: number
  cooldown_until: number | null
  masked: string | null
}
export interface GatewayKey {
  id: string
  name: string
  prefix: string
  enabled: boolean
  created_at: number
  requests: number
  tokens: number
  /** 输入 / 输出 / 缓存（写入+命中）明细，tokens 为四列之和 */
  prompt_tokens: number
  completion_tokens: number
  cache_creation_tokens: number
  cache_read_tokens: number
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
export interface RouteTargetInput {
  provider_id: string
  model: string
  weight: number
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
  /** Anthropic prompt caching：写入缓存的输入 token */
  cache_creation_tokens?: number
  /** Anthropic prompt caching：命中缓存的输入 token */
  cache_read_tokens?: number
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
export interface LogFileEntry {
  name: string
  size_bytes: number
  modified_ts: number
}
export interface LogFilesInfo {
  dir: string
  total_bytes: number
  files: LogFileEntry[]
}
export interface ClearResult {
  removed: number
  freed_bytes: number
}
export interface DataFilesInfo {
  data_dir: string
  db_path: string
  db_size_bytes: number
  key_path: string
}
export interface UsageTotals {
  requests: number
  tokens: number
  /** 输入（未缓存 prompt）*/
  prompt_tokens: number
  /** 输出（completion）*/
  completion_tokens: number
  /** 缓存写入（Anthropic prompt caching）*/
  cache_creation_tokens: number
  /** 缓存命中 */
  cache_read_tokens: number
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
  key_cooldown_enabled: boolean
  log_to_file: boolean
  retry_max: number
  retry_base_ms: number
  health_check_interval_secs: number
}

// ===== OpenCode Go 订阅用量 =====
export interface OcUsageGroup {
  name: string
  percent: number
  reset_in_sec: number | null
  reset_text: string | null
  status: string | null
}
export interface OcAccount {
  id: string
  label: string
  workspace_id: string
  is_default: boolean
  created_at: number
  updated_at: number
  last_query_at: number | null
  last_query_ok: boolean | null
  last_error: string | null
  last_data: string | null
  last_groups: OcUsageGroup[] | null
  masked_cookie: string | null
}
export interface OcUsageResult {
  success: boolean
  reason: string
  data: string
  groups: OcUsageGroup[]
}
