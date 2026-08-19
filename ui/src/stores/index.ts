import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { Provider, GatewayKey, Environment, RouteRule, LogEntry, UsageTotals, UsageDailyPoint, BreakdownRow, Settings, OcAccount, OcUsageResult } from '../api'

export const useProvidersStore = defineStore('providers', () => {
  const list = ref<Provider[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listProviders()
    } finally {
      loading.value = false
    }
  }
  async function reactivate(id: string) {
    await api.reactivateKeys(id)
    await load()
  }
  async function create(name: string, protocol: string, baseUrl: string, environmentId: string | null) {
    await api.createProvider(name, protocol, baseUrl, environmentId)
    await load()
  }
  async function update(
    id: string,
    name: string,
    protocol: string,
    baseUrl: string,
    weight: number,
    timeoutMs: number,
    environmentId: string | null,
  ) {
    await api.updateProvider(id, name, protocol, baseUrl, weight, timeoutMs, environmentId)
    await load()
  }
  async function setEnabled(id: string, enabled: boolean) {
    await api.setProviderEnabled(id, enabled)
    await load()
  }
  async function remove(id: string) {
    await api.deleteProvider(id)
    await load()
  }
  return { list, loading, load, reactivate, create, update, setEnabled, remove }
})

export const useEnvironmentsStore = defineStore('environments', () => {
  const list = ref<Environment[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listEnvironments()
    } finally {
      loading.value = false
    }
  }
  async function create(name: string, headers: Record<string, string>) {
    await api.createEnvironment(name, headers)
    await load()
  }
  async function update(id: string, name: string, headers: Record<string, string>) {
    await api.updateEnvironment(id, name, headers)
    await load()
  }
  async function remove(id: string) {
    await api.deleteEnvironment(id)
    await load()
  }
  return { list, loading, load, create, update, remove }
})

export const useGatewayKeysStore = defineStore('gatewayKeys', () => {
  const list = ref<GatewayKey[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listGatewayKeys()
    } finally {
      loading.value = false
    }
  }
  async function create(name: string) {
    const key = await api.createGatewayKey(name)
    await load()
    return key
  }
  async function setEnabled(id: string, enabled: boolean) {
    await api.setGatewayKeyEnabled(id, enabled)
    await load()
  }
  async function remove(id: string) {
    await api.deleteGatewayKey(id)
    await load()
  }
  return { list, loading, load, create, setEnabled, remove }
})

export const useRoutingStore = defineStore('routing', () => {
  const list = ref<RouteRule[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listRoutes()
    } finally {
      loading.value = false
    }
  }
  async function create(alias: string, strategy: string, targets: api.RouteTargetInput[]) {
    await api.createRoute(alias, strategy, targets)
    await load()
  }
  async function update(id: string, alias: string, strategy: string, enabled: boolean, targets: api.RouteTargetInput[]) {
    await api.updateRoute(id, alias, strategy, enabled, targets)
    await load()
  }
  async function remove(id: string) {
    await api.deleteRoute(id)
    await load()
  }
  return { list, loading, load, create, update, remove }
})

export const useLogsStore = defineStore('logs', () => {
  const list = ref<LogEntry[]>([])
  const total = ref(0)
  const loading = ref(false)
  const page = ref(1)
  const pageSize = ref(50)
  const protocol = ref<string | null>(null)
  const success = ref<boolean | null>(null)
  const search = ref('')
  let loadSeq = 0

  async function load() {
    const seq = ++loadSeq
    loading.value = true
    try {
      const res = await api.listLogs({
        page: page.value,
        pageSize: pageSize.value,
        protocol: protocol.value,
        success: success.value,
        search: search.value,
      })
      // 并发保护：翻页 / 改条数 / NPagination 补发 update:page 会触发多个 load，
      // 只采纳最新一次的结果，过时响应直接丢弃，避免覆盖导致 page 反复跳（闪烁）
      if (seq !== loadSeq) return
      list.value = res.list
      total.value = res.total
      // 越界保护：改每页条数 / 删除数据后，当前页可能超出总页数，回退到第 1 页
      if (page.value > 1 && res.list.length === 0 && res.total > 0) {
        page.value = 1
        await load()
      }
    } finally {
      if (seq === loadSeq) loading.value = false
    }
  }
  async function setPage(p: number) {
    page.value = p
    await load()
  }
  async function setPageSize(s: number) {
    pageSize.value = s
    page.value = 1
    await load()
  }
  async function setFilter(f: { protocol?: string | null; success?: boolean | null; search?: string }) {
    if (f.protocol !== undefined) protocol.value = f.protocol
    if (f.success !== undefined) success.value = f.success
    if (f.search !== undefined) search.value = f.search
    page.value = 1
    await load()
  }
  async function clearAll() {
    await api.clearLogs()
    page.value = 1
    await load()
  }
  async function clearExpired() {
    const n = await api.clearExpiredLogs()
    await load()
    return n
  }
  return { list, total, loading, page, pageSize, protocol, success, search, load, setPage, setPageSize, setFilter, clearAll, clearExpired }
})

export const useUsageStore = defineStore('usage', () => {
  const totals = ref<UsageTotals | null>(null)
  const daily = ref<UsageDailyPoint[]>([])
  const byModel = ref<BreakdownRow[]>([])
  const byProvider = ref<BreakdownRow[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      ;[totals.value, daily.value, byModel.value, byProvider.value] = await Promise.all([
        api.usageTotals(),
        api.usageDaily(7),
        api.usageByModel(),
        api.usageByProvider(),
      ])
    } finally {
      loading.value = false
    }
  }
  return { totals, daily, byModel, byProvider, loading, load }
})

export const useSettingsStore = defineStore('settings', () => {
  const data = ref<Settings | null>(null)
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      data.value = await api.getSettings()
    } finally {
      loading.value = false
    }
  }
  async function update(patch: Settings) {
    await api.updateSettings(patch)
    data.value = { ...patch }
  }
  return { data, loading, load, update }
})

export const useOcAccountsStore = defineStore('ocAccounts', () => {
  const list = ref<OcAccount[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listOcAccounts()
    } finally {
      loading.value = false
    }
  }
  async function create(label: string, authCookie: string, workspaceId: string, isDefault: boolean) {
    await api.addOcAccount(label, authCookie, workspaceId, isDefault)
    await load()
  }
  async function update(
    id: string,
    label: string,
    authCookie: string | null,
    workspaceId: string,
    isDefault: boolean,
  ) {
    await api.updateOcAccount(id, label, authCookie, workspaceId, isDefault)
    await load()
  }
  async function remove(id: string) {
    await api.deleteOcAccount(id)
    await load()
  }
  async function setDefault(id: string) {
    await api.setDefaultOcAccount(id)
    await load()
  }
  // 查询单账号用量：用量返回后就地 patch 该账号的 last_* 字段，不整表重载
  async function queryUsage(id: string): Promise<OcUsageResult> {
    const res = await api.queryOcUsage(id)
    const idx = list.value.findIndex((a) => a.id === id)
    if (idx >= 0) {
      const a = list.value[idx]
      const now = Math.floor(Date.now() / 1000)
      list.value[idx] = {
        ...a,
        last_query_at: now,
        last_query_ok: res.success,
        last_error: res.success ? null : res.reason,
        last_data: res.success ? res.data : null,
        last_groups: res.success ? res.groups : null,
      }
    }
    return res
  }
  return { list, loading, load, create, update, remove, setDefault, queryUsage }
})
