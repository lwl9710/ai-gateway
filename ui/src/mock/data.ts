import type {
  Provider,
  GatewayKey,
  RouteRule,
  LogEntry,
  ModelPricing,
  AppSettings,
  UsagePoint,
  Protocol,
  RequestResult,
} from '../types'

// ===== 简单种子随机（保证刷新后数据稳定，便于评审） =====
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

// ===== 供应商与密钥池 =====
export const providers: Provider[] = [
  {
    id: 'p-openai',
    name: 'OpenAI',
    protocol: 'openai',
    baseUrl: 'https://api.openai.com/v1',
    enabled: true,
    keys: [
      { id: 'k1', label: '主力账号', masked: 'sk-proj-***7Q3A', status: 'active', usageCount: 18420 },
      { id: 'k2', label: '备用账号', masked: 'sk-proj-***9X2F', status: 'active', usageCount: 9821 },
      {
        id: 'k3',
        label: '团队号',
        masked: 'sk-proj-***1B8C',
        status: 'cooldown',
        cooldownUntil: Date.now() + 1000 * 60 * 8,
        usageCount: 5530,
      },
    ],
    timeoutMs: 60000,
    weight: 5,
    latencyMs: 820,
    status: 'online',
    successRate: 0.992,
  },
  {
    id: 'p-anthropic',
    name: 'Anthropic',
    protocol: 'anthropic',
    baseUrl: 'https://api.anthropic.com',
    enabled: true,
    keys: [
      { id: 'k4', label: 'Claude 主号', masked: 'sk-ant-***4K9P', status: 'active', usageCount: 14210 },
      { id: 'k5', label: 'Claude 备号', masked: 'sk-ant-***7D2L', status: 'active', usageCount: 6320 },
    ],
    timeoutMs: 60000,
    weight: 4,
    latencyMs: 1100,
    status: 'online',
    successRate: 0.987,
  },
  {
    id: 'p-deepseek',
    name: 'DeepSeek（OpenAI 兼容）',
    protocol: 'openai',
    baseUrl: 'https://api.deepseek.com/v1',
    enabled: true,
    keys: [{ id: 'k6', label: '默认', masked: 'sk-***2H5T', status: 'active', usageCount: 3120 }],
    timeoutMs: 120000,
    weight: 2,
    latencyMs: 1650,
    status: 'degraded',
    successRate: 0.941,
  },
  {
    id: 'p-azure',
    name: 'Azure OpenAI',
    protocol: 'openai',
    baseUrl: 'https://my-deploy.openai.azure.com',
    enabled: false,
    keys: [{ id: 'k7', label: '企业部署', masked: '***E7R9', status: 'disabled', usageCount: 0 }],
    timeoutMs: 60000,
    weight: 3,
    latencyMs: 0,
    status: 'offline',
    successRate: 0,
  },
]

// ===== 网关密钥 =====
export const gatewayKeys: GatewayKey[] = [
  {
    id: 'gk1',
    name: '个人主力',
    key: 'gw-a1b2c3d4e5f6',
    enabled: true,
    allowedModels: ['*'],
    allowedProviders: ['p-openai', 'p-anthropic', 'p-deepseek'],
    rpmLimit: 60,
    dailyLimitUsd: 10,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 30,
    usageToday: { requests: 1240, tokens: 2840000, costUsd: 6.42 },
  },
  {
    id: 'gk2',
    name: 'Claude Code',
    key: 'gw-7f8g9h0j1k2l',
    enabled: true,
    allowedModels: ['claude-sonnet', 'claude-haiku'],
    allowedProviders: ['p-anthropic'],
    rpmLimit: 30,
    dailyLimitUsd: 5,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 14,
    usageToday: { requests: 520, tokens: 1310000, costUsd: 3.18 },
  },
  {
    id: 'gk3',
    name: '开发测试',
    key: 'gw-z9y8x7w6v5u4',
    enabled: true,
    allowedModels: ['gpt-4o-mini', 'deepseek-chat'],
    allowedProviders: ['p-openai', 'p-deepseek'],
    rpmLimit: 20,
    dailyLimitUsd: 2,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 7,
    usageToday: { requests: 312, tokens: 540000, costUsd: 0.87 },
  },
  {
    id: 'gk4',
    name: '临时（已过期）',
    key: 'gw-q1w2e3r4t5y6',
    enabled: false,
    allowedModels: ['gpt-4o'],
    allowedProviders: ['p-openai'],
    rpmLimit: 10,
    dailyLimitUsd: 1,
    createdAt: Date.now() - 1000 * 60 * 60 * 24 * 60,
    expiresAt: Date.now() - 1000 * 60 * 60 * 24 * 2,
    usageToday: { requests: 0, tokens: 0, costUsd: 0 },
  },
]

// ===== 模型路由别名 =====
export const routeRules: RouteRule[] = [
  {
    id: 'r1',
    alias: 'gpt-4o',
    strategy: 'weighted',
    enabled: true,
    requestsToday: 842,
    targets: [{ providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 10 }],
  },
  {
    id: 'r2',
    alias: 'gpt-4o-mini',
    strategy: 'weighted',
    enabled: true,
    requestsToday: 1530,
    targets: [{ providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o-mini', weight: 10 }],
  },
  {
    id: 'r3',
    alias: 'claude-sonnet',
    strategy: 'fallback',
    enabled: true,
    requestsToday: 720,
    targets: [
      { providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-sonnet-4', weight: 10 },
      { providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 5 },
    ],
  },
  {
    id: 'r4',
    alias: 'claude-haiku',
    strategy: 'weighted',
    enabled: true,
    requestsToday: 410,
    targets: [{ providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-haiku-4', weight: 10 }],
  },
  {
    id: 'r5',
    alias: 'deepseek-chat',
    strategy: 'weighted',
    enabled: true,
    requestsToday: 233,
    targets: [{ providerId: 'p-deepseek', providerName: 'DeepSeek', model: 'deepseek-chat', weight: 10 }],
  },
  {
    id: 'r6',
    alias: 'smart',
    strategy: 'fallback',
    enabled: true,
    requestsToday: 188,
    targets: [
      { providerId: 'p-openai', providerName: 'OpenAI', model: 'gpt-4o', weight: 10 },
      { providerId: 'p-anthropic', providerName: 'Anthropic', model: 'claude-sonnet-4', weight: 8 },
      { providerId: 'p-deepseek', providerName: 'DeepSeek', model: 'deepseek-chat', weight: 4 },
    ],
  },
]

// ===== 模型单价（内置，可编辑覆盖） =====
export const pricing: ModelPricing[] = [
  { model: 'gpt-4o', inputPer1k: 0.0025, outputPer1k: 0.01 },
  { model: 'gpt-4o-mini', inputPer1k: 0.00015, outputPer1k: 0.0006 },
  { model: 'claude-sonnet-4', inputPer1k: 0.003, outputPer1k: 0.015 },
  { model: 'claude-haiku-4', inputPer1k: 0.001, outputPer1k: 0.005 },
  { model: 'deepseek-chat', inputPer1k: 0.00027, outputPer1k: 0.0011 },
]

// ===== 系统设置 =====
export const settings: AppSettings = {
  listenHost: '127.0.0.1',
  port: 8787,
  logBody: false,
  logRetentionDays: 14,
  concurrencyPerProvider: 8,
}

// ===== 请求日志（生成 ~64 条，覆盖最近 12 小时） =====
const modelMeta: Record<string, { id: string; name: string; protocol: Protocol }> = {
  'gpt-4o': { id: 'p-openai', name: 'OpenAI', protocol: 'openai' },
  'gpt-4o-mini': { id: 'p-openai', name: 'OpenAI', protocol: 'openai' },
  'claude-sonnet-4': { id: 'p-anthropic', name: 'Anthropic', protocol: 'anthropic' },
  'claude-haiku-4': { id: 'p-anthropic', name: 'Anthropic', protocol: 'anthropic' },
  'deepseek-chat': { id: 'p-deepseek', name: 'DeepSeek', protocol: 'openai' },
}
const modelNames = Object.keys(modelMeta)
const enabledKeys = gatewayKeys.filter((k) => k.enabled)

function genLogs(n: number): LogEntry[] {
  const logs: LogEntry[] = []
  for (let i = 0; i < n; i++) {
    const model = pick(modelNames)
    const prov = modelMeta[model]
    const gk = pick(enabledKeys)
    const r = rand()
    let result: RequestResult = 'success'
    let status = 200
    if (r > 0.965) {
      result = 'rate_limited'
      status = 429
    } else if (r > 0.935) {
      result = 'error'
      status = pick([500, 502, 504])
    }
    const promptT = randInt(120, 4200)
    const compT = result === 'success' ? randInt(60, 2600) : randInt(0, 120)
    const p = pricing.find((x) => x.model === model)!
    const cost = round((promptT / 1000) * p.inputPer1k + (compT / 1000) * p.outputPer1k)
    logs.push({
      id: 'log-' + i,
      time: Date.now() - randInt(0, 1000 * 60 * 60 * 12) - i * 1000 * 25,
      gatewayKeyName: gk.name,
      gatewayKeyMasked: gk.key.slice(0, 7) + '***',
      clientProtocol: pick<Protocol>(['openai', 'openai', 'openai', 'anthropic']),
      providerId: prov.id,
      providerName: prov.name,
      model,
      status,
      result,
      latencyMs: result === 'success' ? randInt(380, 3200) : randInt(5000, 30000),
      promptTokens: promptT,
      completionTokens: compT,
      costUsd: cost,
      stream: rand() > 0.3,
      error: result === 'success' ? undefined : (result === 'rate_limited' ? 'HTTP 429 上游限流，已冷却并尝试下一候选' : `HTTP ${status} 上游错误`),
    })
  }
  return logs.sort((a, b) => b.time - a.time)
}
export const logs: LogEntry[] = genLogs(64)

// ===== 用量趋势 =====
function genTrend(days: number, hourly = false): UsagePoint[] {
  const pts: UsagePoint[] = []
  for (let i = days - 1; i >= 0; i--) {
    const t = new Date(Date.now() - i * (hourly ? 3600000 : 86400000))
    const label = hourly
      ? String(t.getHours()).padStart(2, '0') + ':00'
      : `${String(t.getMonth() + 1).padStart(2, '0')}-${String(t.getDate()).padStart(2, '0')}`
    const requests = hourly ? randInt(40, 260) : randInt(1200, 3200)
    const tokens = requests * randInt(1400, 2600)
    pts.push({
      label,
      requests,
      tokens,
      costUsd: Math.round((tokens / 1_000_000) * randInt(22, 34) * 100) / 100,
    })
  }
  return pts
}
export const usageTrend: UsagePoint[] = genTrend(7)
export const usageHourly: UsagePoint[] = genTrend(24, true)
