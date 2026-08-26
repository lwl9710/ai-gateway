// 独立 Vite 预览模式（非 Tauri）下的数据源：直接产出与 Rust serde 对齐的
// snake_case 结构（与真实 invoke 返回同形），不再经过 camel→snake 映射层。
// 种子随机保证刷新后数据稳定，便于预览与评审。
import type {
  Provider,
  ProviderKey,
  GatewayKey,
  Environment,
  RouteRule,
  LogEntry,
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
} from './types'

// ===== 种子随机 =====
let seed = 20260806
function rand() {
  seed = (seed * 1103515245 + 12345) & 0x7fffffff
  return seed / 0x7fffffff
}
function randInt(min: number, max: number) {
  return Math.floor(rand() * (max - min + 1)) + min
}
function pick<T>(arr: T[]): T {
  return arr[Math.floor(rand() * arr.length)]
}
const round = (n: number, d = 4) => Math.round(n * 10 ** d) / 10 ** d

// ===== 原始数据（比 DTO 丰富，用于派生密钥池统计 / 费用估算）=====
interface RawKey {
  id: string
  label: string
  masked: string
  status: 'active' | 'cooldown' | 'disabled'
  cooldownUntil?: number // Unix 毫秒
  usageCount: number
  createdAt: number // Unix 秒
}
interface RawProvider {
  id: string
  name: string
  protocol: string
  baseUrl: string
  enabled: boolean
  keys: RawKey[]
  timeoutMs: number
  weight: number
  environmentId?: string
}
const rawProviders: RawProvider[] = [
  {
    id: 'p-openai',
    name: 'OpenAI',
    protocol: 'openai',
    baseUrl: 'https://api.openai.com/v1',
    enabled: true,
    keys: [
      { id: 'k1', label: '主力账号', masked: 'sk-proj-***7Q3A', status: 'active', usageCount: 18420, createdAt: 1717000000 },
      { id: 'k2', label: '备用账号', masked: 'sk-proj-***9X2F', status: 'active', usageCount: 9821, createdAt: 1717600000 },
      { id: 'k3', label: '团队号', masked: 'sk-proj-***1B8C', status: 'cooldown', cooldownUntil: Date.now() + 1000 * 60 * 8, usageCount: 5530, createdAt: 1718200000 },
    ],
    timeoutMs: 60000,
    weight: 5,
    environmentId: 'env-openai-cli',
  },
  {
    id: 'p-anthropic',
    name: 'Anthropic',
    protocol: 'anthropic',
    baseUrl: 'https://api.anthropic.com',
    enabled: true,
    keys: [
      { id: 'k4', label: 'Claude 主号', masked: 'sk-ant-***4K9P', status: 'active', usageCount: 14210, createdAt: 1717000000 },
      { id: 'k5', label: 'Claude 备号', masked: 'sk-ant-***7D2L', status: 'active', usageCount: 6320, createdAt: 1717600000 },
    ],
    timeoutMs: 60000,
    weight: 4,
    environmentId: 'env-claude-cli',
  },
  {
    id: 'p-deepseek',
    name: 'DeepSeek（OpenAI 兼容）',
    protocol: 'openai',
    baseUrl: 'https://api.deepseek.com/v1',
    enabled: true,
    keys: [{ id: 'k6', label: '默认', masked: 'sk-***2H5T', status: 'active', usageCount: 3120, createdAt: 1718200000 }],
    timeoutMs: 120000,
    weight: 2,
  },
  {
    id: 'p-azure',
    name: 'Azure OpenAI',
    protocol: 'openai',
    baseUrl: 'https://my-deploy.openai.azure.com',
    enabled: false,
    keys: [{ id: 'k7', label: '企业部署', masked: '***E7R9', status: 'disabled', usageCount: 0, createdAt: 1717000000 }],
    timeoutMs: 60000,
    weight: 3,
  },
]

interface RawEnvironment {
  id: string
  name: string
  headers: Record<string, string>
  createdAt: number
}
const rawEnvironments: RawEnvironment[] = [
  {
    id: 'env-claude-cli',
    name: 'Claude Code CLI',
    headers: {
      'User-Agent': 'claude-cli/2.1.0 (external, cli)',
      'x-stainless-lang': 'js',
      'x-stainless-runtime': 'node',
      'anthropic-beta': 'claude-code-20250219',
    },
    createdAt: 1718300000,
  },
  {
    id: 'env-openai-cli',
    name: 'Codex CLI',
    headers: {
      'User-Agent': 'codex_cli_rs/0.42.0',
      'originator': 'codex_cli_rs',
      'OpenAI-Beta': 'responses=experimental',
    },
    createdAt: 1718300100,
  },
  {
    id: 'env-browser',
    name: 'Chrome 浏览器',
    headers: {
      'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
      'Accept-Language': 'zh-CN,zh;q=0.9,en;q=0.8',
    },
    createdAt: 1718300200,
  },
]

interface RawGwKey {
  id: string
  name: string
  key: string
  enabled: boolean
  createdAt: number // Unix 毫秒
  usage: { requests: number; tokens: number; costUsd: number }
}
const rawGatewayKeys: RawGwKey[] = [
  {
    id: 'gk1', name: '个人主力', key: 'gw-a1b2c3d4e5f6', enabled: true,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 30,
    usage: { requests: 1240, tokens: 2840000, costUsd: 6.42 },
  },
  {
    id: 'gk2', name: 'Claude Code', key: 'gw-7f8g9h0j1k2l', enabled: true,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 14,
    usage: { requests: 520, tokens: 1310000, costUsd: 3.18 },
  },
  {
    id: 'gk3', name: '开发测试', key: 'gw-z9y8x7w6v5u4', enabled: true,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 7,
    usage: { requests: 312, tokens: 540000, costUsd: 0.87 },
  },
  {
    id: 'gk4', name: '临时（已过期）', key: 'gw-q1w2e3r4t5y6', enabled: false,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 60,
    usage: { requests: 0, tokens: 0, costUsd: 0 },
  },
]

interface RawTarget { providerId: string; providerName: string; model: string; weight: number }
interface RawRoute { id: string; alias: string; strategy: string; enabled: boolean; targets: RawTarget[] }
const rawRoutes: RawRoute[] = [
  { id: 'r1', alias: 'gpt-4o', strategy: 'weighted', enabled: true, targets: [{ providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 10 }] },
  { id: 'r2', alias: 'gpt-4o-mini', strategy: 'weighted', enabled: true, targets: [{ providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o-mini', weight: 10 }] },
  {
    id: 'r3', alias: 'claude-sonnet', strategy: 'fallback', enabled: true,
    targets: [
      { providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-sonnet-4', weight: 10 },
      { providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 5 },
    ],
  },
  { id: 'r4', alias: 'claude-haiku', strategy: 'weighted', enabled: true, targets: [{ providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-haiku-4', weight: 10 }] },
  { id: 'r5', alias: 'deepseek-chat', strategy: 'weighted', enabled: true, targets: [{ providerId: 'p-deepseek', providerName: 'DeepSeek', model: 'deepseek-chat', weight: 10 }] },
  {
    id: 'r6', alias: 'smart', strategy: 'fallback', enabled: true,
    targets: [
      { providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 10 },
      { providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-sonnet-4', weight: 8 },
      { providerId: 'p-deepseek', providerName: 'DeepSeek', model: 'deepseek-chat', weight: 4 },
    ],
  },
]

// 模型单价（用于日志费用估算；内置，与后端 seed 同源）
const pricing: Record<string, { input: number; output: number }> = {
  'gpt-4o': { input: 0.0025, output: 0.01 },
  'gpt-4o-mini': { input: 0.00015, output: 0.0006 },
  'claude-sonnet-4': { input: 0.003, output: 0.015 },
  'claude-haiku-4': { input: 0.001, output: 0.005 },
  'deepseek-chat': { input: 0.00027, output: 0.0011 },
}

const SETTINGS: Settings = {
  listen_host: '127.0.0.1', port: 8787, log_body: false, log_retention_days: 14,
  key_cooldown_enabled: true, log_to_file: false, retry_max: 2, retry_base_ms: 500,
  health_check_interval_secs: 30,
}

// ===== 请求日志（生成 ~300 条，覆盖最近 13 天，直接产出 LogEntry 形状；
// 跨多天是为了让总览的日期区间筛选在预览下可见效果）=====
const modelMeta: Record<string, { id: string; name: string; protocol: string }> = {
  'gpt-4o': { id: 'p-openai', name: 'OpenAI', protocol: 'openai' },
  'gpt-4o-mini': { id: 'p-openai', name: 'OpenAI', protocol: 'openai' },
  'claude-sonnet-4': { id: 'p-anthropic', name: 'Anthropic', protocol: 'anthropic' },
  'claude-haiku-4': { id: 'p-anthropic', name: 'Anthropic', protocol: 'anthropic' },
  'deepseek-chat': { id: 'p-deepseek', name: 'DeepSeek', protocol: 'openai' },
}
const modelNames = Object.keys(modelMeta)
// 别名 → 上游模型名（模拟路由改写，展示「模型 / 上游模型」两列的差异）
const upstreamName: Record<string, string> = {
  'gpt-4o': 'gpt-4o-2024-08-06',
  'gpt-4o-mini': 'gpt-4o-mini-2024-07-18',
  'claude-sonnet-4': 'claude-sonnet-4-20250514',
  'claude-haiku-4': 'claude-haiku-4-20251001',
  'deepseek-chat': 'deepseek-chat',
}

function genLogs(n: number): LogEntry[] {
  const enabledKeys = rawGatewayKeys.filter((k) => k.enabled)
  const logs: LogEntry[] = []
  for (let i = 0; i < n; i++) {
    const model = pick(modelNames)
    const prov = modelMeta[model]
    const r = rand()
    let success = true
    let status = 200
    if (r > 0.965) {
      success = false
      status = 429
    } else if (r > 0.935) {
      success = false
      status = pick([500, 502, 504])
    }
    const promptT = randInt(120, 4200)
    const compT = success ? randInt(60, 2600) : randInt(0, 120)
    // Anthropic prompt caching：claude 系列大部分输入走缓存（命中为主、少量写入）
    const cached = prov.protocol === 'anthropic' ? randInt(Math.floor(promptT * 0.5), Math.floor(promptT * 2.4)) : 0
    const cacheRead = success ? cached : 0
    const cacheCreate = cacheRead > 0 && rand() > 0.6 ? randInt(80, Math.floor(promptT * 0.6)) : 0
    const p = pricing[model]
    logs.push({
      id: 'log-' + i,
      ts: Math.floor((Date.now() - randInt(0, 1000 * 60 * 60 * 24 * 13) - i * 1000 * 25) / 1000),
      gateway_key_id: null,
      provider_name: prov.name,
      provider_protocol: prov.protocol,
      model,
      upstream_model: upstreamName[model] ?? model,
      protocol: pick(['openai', 'openai', 'openai', 'anthropic']),
      prompt_tokens: promptT,
      completion_tokens: compT,
      cache_creation_tokens: cacheCreate,
      cache_read_tokens: cacheRead,
      cost_usd: round((promptT / 1000) * p.input + (compT / 1000) * p.output),
      latency_ms: success ? randInt(380, 3200) : randInt(5000, 30000),
      status,
      success,
      stream: rand() > 0.3,
      is_final: true,
      error: success
        ? null
        : status === 429
          ? 'HTTP 429 上游限流，已冷却并尝试下一候选'
          : `HTTP ${status} 上游错误`,
    })
  }
  return logs.sort((a, b) => b.ts - a.ts)
}
const logs = genLogs(300)

// ===== 订阅用量（多平台统一）=====
const subAccounts: SubscriptionAccount[] = [
  {
    id: 'oc-main', platform: 'opencode', label: '主账号', meta: { workspace_id: 'wrk_main_2026' }, is_default: true,
    created_at: 1717600000, updated_at: 1717600000,
    last_query_at: Math.floor(Date.now() / 1000) - 120, last_query_ok: true,
    last_error: null, last_data: '滚动 0% (5h) | 周 7% (2d4h) | 月 3% (29d11h)',
    last_groups: [
      { name: 'rolling', label: '滚动用量', percent: 0, detail: null, reset_in_sec: 18000, reset_text: '5h', status: 'ok' },
      { name: 'weekly', label: '每周用量', percent: 7, detail: null, reset_in_sec: 189112, reset_text: '2d4h', status: 'ok' },
      { name: 'monthly', label: '每月用量', percent: 3, detail: null, reset_in_sec: 2547316, reset_text: '29d11h', status: 'ok' },
    ],
    last_extra: null,
    masked_credential: 'auth_8b3f…3a91',
  },
  {
    id: 'oc-backup', platform: 'opencode', label: '备用账号', meta: { workspace_id: 'wrk_backup' }, is_default: false,
    created_at: 1717600100, updated_at: 1717600100,
    last_query_at: Math.floor(Date.now() / 1000) - 3600, last_query_ok: false,
    last_error: '登录凭证已失效，请重新获取 auth cookie；若 cookie 确认有效，请检查 workspace_id 是否正确',
    last_data: null, last_groups: null, last_extra: null, masked_credential: 'auth_2c1a…77e4',
  },
  {
    id: 'oc-team', platform: 'opencode', label: '团队号', meta: { workspace_id: 'wrk_team' }, is_default: false,
    created_at: 1717600200, updated_at: 1717600200,
    last_query_at: Math.floor(Date.now() / 1000) - 60, last_query_ok: true,
    last_error: null, last_data: '滚动 62% (1h30m) | 周 88% (1d) | 月 91% (21d13h)',
    last_groups: [
      { name: 'rolling', label: '滚动用量', percent: 62, detail: null, reset_in_sec: 5400, reset_text: '1h30m', status: 'ok' },
      { name: 'weekly', label: '每周用量', percent: 88, detail: null, reset_in_sec: 86400, reset_text: '1d', status: 'warning' },
      { name: 'monthly', label: '每月用量', percent: 91, detail: null, reset_in_sec: 1864311, reset_text: '21d13h', status: 'warning' },
    ],
    last_extra: null,
    masked_credential: 'auth_fe09…1b2c',
  },
  {
    id: 'kimi-main', platform: 'kimi', label: 'Kimi 主号', meta: {}, is_default: true,
    created_at: 1717600300, updated_at: 1717600300,
    last_query_at: Math.floor(Date.now() / 1000) - 45, last_query_ok: true,
    last_error: null, last_data: '额度 已用 6 / 100，剩余 94 | 并发上限 20',
    last_groups: [
      { name: 'window_300m', label: '5小时额度', percent: 1, detail: null, reset_in_sec: 12600, reset_text: null, status: null },
      { name: 'period', label: '周额度', percent: 6, detail: null, reset_in_sec: 518400, reset_text: null, status: null },
    ],
    last_extra: { membership_level: 'LEVEL_INTERMEDIATE', region: 'REGION_CN', parallel_limit: '20', auth_scope: 'FEATURE_CODING' },
    masked_credential: 'sk-kimi-••••…5vKQ',
  },
  {
    id: 'vol-main', platform: 'volcengine', label: '火山主号', meta: {}, is_default: true,
    created_at: 1717600400, updated_at: 1717600400,
    last_query_at: Math.floor(Date.now() / 1000) - 30, last_query_ok: true,
    last_error: null, last_data: '0%（当前时段暂无调用） | 8% | 4%',
    last_groups: [
      // session 档无活跃窗口：ResetTimestamp=-1 → reset_in_sec=null（前端显示「当前时段暂无调用」）
      { name: 'rolling', label: '5小时用量', percent: 0, detail: null, reset_in_sec: null, reset_text: null, status: null },
      { name: 'weekly', label: '每周用量', percent: 8, detail: null, reset_in_sec: 113017, reset_text: null, status: null },
      { name: 'monthly', label: '每月用量', percent: 4, detail: null, reset_in_sec: 2618616, reset_text: null, status: null },
    ],
    last_extra: { plan_status: 'Running' },
    masked_credential: 'h-1na_••••…9xWd',
  },
  {
    // 查询失败但保留上次成功快照的降级态（错误条 + 旧快照降透明）
    id: 'kimi-backup', platform: 'kimi', label: 'Kimi 备用号', meta: {}, is_default: false,
    created_at: 1717600350, updated_at: 1717600350,
    last_query_at: Math.floor(Date.now() / 1000) - 3600 * 11, last_query_ok: false,
    last_error: '认证已过期（401），请更新 Bearer Token',
    last_data: '额度 已用 58 / 100，剩余 42 | 并发上限 20',
    last_groups: [
      { name: 'window_300m', label: '5小时额度', percent: 34, detail: null, reset_in_sec: 4200, reset_text: null, status: null },
      { name: 'period', label: '周额度', percent: 58, detail: null, reset_in_sec: 129600, reset_text: null, status: null },
    ],
    last_extra: null,
    masked_credential: 'sk-kimi-••••…8pQz',
  },
]

// ===== DTO 派生 =====
function providerDto(p: RawProvider): Provider {
  const cool = p.keys
    .filter((k) => k.status === 'cooldown' && k.cooldownUntil)
    .map((k) => Math.floor((k.cooldownUntil as number) / 1000))
  return {
    id: p.id,
    name: p.name,
    protocol: p.protocol,
    base_url: p.baseUrl,
    enabled: p.enabled,
    active_keys: p.keys.filter((k) => k.status === 'active').length,
    cooldown_keys: p.keys.filter((k) => k.status === 'cooldown').length,
    disabled_keys: p.keys.filter((k) => k.status === 'disabled').length,
    cooldown_until: cool.length ? Math.min(...cool) : null,
    weight: p.weight,
    timeout_ms: p.timeoutMs,
    environment_id: p.environmentId ?? null,
    environment_name: p.environmentId
      ? rawEnvironments.find((f) => f.id === p.environmentId)?.name ?? null
      : null,
  }
}
function environmentDto(f: RawEnvironment): Environment {
  return {
    id: f.id,
    name: f.name,
    headers: { ...f.headers },
    created_at: f.createdAt,
    usage_count: rawProviders.filter((p) => p.environmentId === f.id).length,
  }
}
function providerKeyDto(k: RawKey): ProviderKey {
  return {
    id: k.id,
    label: k.label,
    status: k.status,
    usage_count: k.usageCount,
    created_at: k.createdAt,
    cooldown_until: k.cooldownUntil ? Math.floor(k.cooldownUntil / 1000) : null,
    masked: k.masked,
  }
}
function gwKeyDto(k: RawGwKey): GatewayKey {
  // 明细按演示比例拆分（输入 55% / 输出 20% / 缓存写入 15% / 命中 10%），仅预览模式使用
  const t = k.usage.tokens
  return {
    id: k.id, name: k.name, prefix: k.key.slice(0, 7), enabled: k.enabled,
    created_at: Math.floor(k.createdAt / 1000),
    requests: k.usage.requests, tokens: t, cost_usd: k.usage.costUsd,
    prompt_tokens: Math.round(t * 0.55),
    completion_tokens: Math.round(t * 0.2),
    cache_creation_tokens: Math.round(t * 0.15),
    cache_read_tokens: t - Math.round(t * 0.55) - Math.round(t * 0.2) - Math.round(t * 0.15),
  }
}
function breakdown(rows: LogEntry[], by: (l: LogEntry) => string | null): BreakdownRow[] {
  const m: Record<string, number> = {}
  rows.forEach((l) => {
    const key = by(l)
    if (key) m[key] = (m[key] || 0) + 1
  })
  return Object.entries(m)
    .map(([label, requests]) => ({ label, requests, tokens: requests * 1500, cost_usd: requests * 0.01 }))
    .sort((a, b) => b.requests - a.requests)
}

// ===== mock API（与 api/index.ts 各函数一一对应）=====
export async function listProviders(): Promise<Provider[]> {
  return rawProviders.map(providerDto)
}
export async function listProviderKeys(providerId: string): Promise<ProviderKey[]> {
  return (rawProviders.find((p) => p.id === providerId)?.keys ?? []).map(providerKeyDto)
}
export async function fetchProviderModels(_providerId?: string): Promise<string[]> {
  return ['gpt-4o', 'gpt-4o-mini', 'claude-sonnet-4-5', 'claude-haiku-4-5', 'deepseek-chat', 'kimi-k2-0905-preview']
}
export async function listGatewayKeys(): Promise<GatewayKey[]> {
  return rawGatewayKeys.map(gwKeyDto)
}
export async function listRoutes(): Promise<RouteRule[]> {
  return rawRoutes.map((r) => ({
    id: r.id, alias: r.alias, strategy: r.strategy, enabled: r.enabled,
    targets: r.targets.map((t, i) => ({
      provider_id: t.providerId, provider_name: t.providerName, model: t.model, weight: t.weight, position: i,
    })),
  }))
}
export async function listLogs(params: {
  page?: number
  pageSize?: number
  protocol?: string | null
  success?: boolean | null
  search?: string
}): Promise<LogPage> {
  const page = params.page ?? 1
  const pageSize = params.pageSize ?? 50
  let rows = logs
  if (params.protocol) rows = rows.filter((r) => r.protocol === params.protocol)
  if (params.success === true) rows = rows.filter((r) => r.success)
  if (params.success === false) rows = rows.filter((r) => !r.success)
  if (params.search) {
    const q = params.search.toLowerCase()
    rows = rows.filter((r) => (r.model || '').toLowerCase().includes(q) || (r.provider_name || '').toLowerCase().includes(q))
  }
  const total = rows.length
  return { list: rows.slice((page - 1) * pageSize, page * pageSize), total, page, page_size: pageSize }
}
// 用量筛选（与后端同口径）：模型多选取 COALESCE(upstream_model, model, '?')，ts 区间 [from, to)
function inFilter(l: LogEntry, f: UsageFilter): boolean {
  if (f.models?.length && !f.models.includes(l.upstream_model ?? l.model ?? '?')) return false
  if (f.fromTs != null && l.ts < f.fromTs) return false
  if (f.toTs != null && l.ts >= f.toTs) return false
  return true
}
export async function usageTotals(f: UsageFilter = {}): Promise<UsageTotals> {
  const rows = logs.filter((l) => inFilter(l, f))
  const sum = (pick: (l: LogEntry) => number) => rows.reduce((s, l) => s + pick(l), 0)
  const prompt = sum((l) => l.prompt_tokens)
  const completion = sum((l) => l.completion_tokens)
  const cacheCreate = sum((l) => l.cache_creation_tokens ?? 0)
  const cacheRead = sum((l) => l.cache_read_tokens ?? 0)
  return {
    requests: rows.length,
    tokens: prompt + completion + cacheCreate + cacheRead,
    cost_usd: round(sum((l) => l.cost_usd), 2),
    success_count: rows.filter((l) => l.success).length,
    prompt_tokens: prompt,
    completion_tokens: completion,
    cache_creation_tokens: cacheCreate,
    cache_read_tokens: cacheRead,
  }
}
export async function usageDaily(f: UsageFilter = {}): Promise<UsageDailyPoint[]> {
  const rows = logs.filter((l) => inFilter(l, f))
  const buckets = new Map<string, { first: number; requests: number; tokens: number; cost: number }>()
  for (const l of rows) {
    const t = new Date(l.ts * 1000)
    const day = `${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`
    const b = buckets.get(day) ?? { first: l.ts, requests: 0, tokens: 0, cost: 0 }
    b.first = Math.min(b.first, l.ts)
    b.requests += 1
    b.tokens += l.prompt_tokens + l.completion_tokens + (l.cache_creation_tokens ?? 0) + (l.cache_read_tokens ?? 0)
    b.cost += l.cost_usd
    buckets.set(day, b)
  }
  // 与后端一致：按桶内最早 ts 升序（day 字符串跨年错序）
  return [...buckets.entries()]
    .sort((a, b) => a[1].first - b[1].first)
    .map(([day, b]) => ({ day, requests: b.requests, tokens: b.tokens, cost_usd: round(b.cost, 2) }))
}
export async function usageByModel(f: UsageFilter = {}): Promise<BreakdownRow[]> {
  return breakdown(logs.filter((l) => inFilter(l, f)), (l) => l.upstream_model ?? l.model)
}
export async function usageByProvider(f: UsageFilter = {}): Promise<BreakdownRow[]> {
  return breakdown(logs.filter((l) => inFilter(l, f)), (l) => l.provider_name)
}
export async function usageModels(): Promise<string[]> {
  return [...new Set(logs.map((l) => l.upstream_model ?? l.model ?? '?'))].sort()
}
export async function getSettings(): Promise<Settings> {
  return { ...SETTINGS }
}
export async function checkGatewayHealth(): Promise<boolean> {
  return false // 预览模式无真实监听
}
export async function restartGateway(): Promise<string> {
  return ''
}
export async function backupDb(): Promise<string> {
  return ''
}
export async function clearExpiredLogs(): Promise<number> {
  return 0
}
export async function listLogFiles(): Promise<LogFilesInfo> {
  return { dir: '', total_bytes: 0, files: [] }
}
export async function clearLogFiles(): Promise<ClearResult> {
  return { removed: 0, freed_bytes: 0 }
}
export async function dataFilesInfo(): Promise<DataFilesInfo> {
  return { data_dir: '', db_path: '', db_size_bytes: 0, key_path: '' }
}
export async function exportConfig(): Promise<unknown> {
  return { version: 1, providers: [], routes: [], settings: SETTINGS, pricing: [] }
}
export async function listSubscriptionAccounts(): Promise<SubscriptionAccount[]> {
  // 拷贝返回：store 会就地 patch 查询结果，不能污染模块数据
  return subAccounts.map((a) => ({ ...a }))
}
export async function addSubscriptionAccount(): Promise<string> {
  return 'sa-mock' + Math.random().toString(36).slice(2, 8)
}
export async function querySubscriptionUsage(accountId: string): Promise<SubscriptionUsageResult> {
  // 备用账号返回凭证失效，kimi/volcengine 账号回放快照形状，其余返回 opencode 用量
  if (accountId === 'oc-backup') {
    return {
      success: false,
      reason: '登录凭证已失效，请重新获取 auth cookie；若 cookie 确认有效，请检查 workspace_id 是否正确',
      data: '',
      groups: [],
      extra: {},
    }
  }
  const acc = subAccounts.find((a) => a.id === accountId)
  if (acc && (acc.platform === 'kimi' || acc.platform === 'volcengine')) {
    const groups = acc.last_groups ?? []
    return {
      success: true,
      reason: '',
      data: acc.last_data ?? '',
      groups,
      extra: acc.last_extra ?? {},
    }
  }
  const groups = (accountId === 'oc-team' ? subAccounts[2].last_groups : subAccounts[0].last_groups) ?? []
  return {
    success: true,
    reason: '',
    data:
      '滚动 ' + groups[0]?.percent + '% (' + groups[0]?.reset_text + ') | 周 ' +
      groups[1]?.percent + '% (' + groups[1]?.reset_text + ') | 月 ' + groups[2]?.percent +
      '% (' + groups[2]?.reset_text + ')',
    groups,
    extra: {},
  }
}

// —— 生效即过的空实现（写操作在预览模式下不落盘）——
const noop: (...args: unknown[]) => Promise<void> = async () => {}
export const reactivateKeys = noop
export const addProviderKey = async (): Promise<string> => 'pk-mock'
export const deleteProviderKey = noop
export const disableProviderKey = noop
export const enableProviderKey = noop
export const createGatewayKey = async (): Promise<string> => 'gw-mock' + Math.random().toString(36).slice(2, 12)
export const setGatewayKeyEnabled = noop
export const deleteGatewayKey = noop
export const clearLogs = noop
export const openDir = noop
export const revealPath = noop
export const vacuumDb = noop
export const resetAllData = noop
export const updateSettings = noop
export const importConfig = noop
export const createProvider = noop
export const updateProvider = noop
export const setProviderEnabled = noop
export const deleteProvider = noop
// 环境 mock：读走真实数据（含 usage_count），写操作在预览模式下为空实现
export async function listEnvironments(): Promise<Environment[]> {
  return rawEnvironments.map(environmentDto)
}
export async function createEnvironment(_name: string, _headers: Record<string, string>): Promise<string> {
  return 'env-mock' + Math.random().toString(36).slice(2, 10)
}
export const updateEnvironment = noop
export const deleteEnvironment = noop
export const createRoute = noop
export const updateRoute = noop
export const deleteRoute = noop
export const updateSubscriptionAccount = noop
export const deleteSubscriptionAccount = noop
export const setDefaultSubscriptionAccount = noop
