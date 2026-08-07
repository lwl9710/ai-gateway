import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { Provider, GatewayKey, RouteRule, LogEntry, UsageTotals, UsageDailyPoint, BreakdownRow, Settings } from '../api'

export const useProvidersStore = defineStore('providers', () => {
  const list = ref<Provider[]>([])
  async function load() {
    list.value = await api.listProviders()
  }
  async function setKey(id: string, plaintext: string) {
    await api.setProviderKey(id, plaintext)
    await load()
  }
  async function reactivate(id: string) {
    await api.reactivateKeys(id)
    await load()
  }
  async function create(name: string, protocol: string, baseUrl: string) {
    await api.createProvider(name, protocol, baseUrl)
    await load()
  }
  async function update(
    id: string,
    name: string,
    protocol: string,
    baseUrl: string,
    weight: number,
    timeoutMs: number,
  ) {
    await api.updateProvider(id, name, protocol, baseUrl, weight, timeoutMs)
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
  return { list, load, setKey, reactivate, create, update, setEnabled, remove }
})

export const useGatewayKeysStore = defineStore('gatewayKeys', () => {
  const list = ref<GatewayKey[]>([])
  async function load() {
    list.value = await api.listGatewayKeys()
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
  return { list, load, create, setEnabled, remove }
})

export const useRoutingStore = defineStore('routing', () => {
  const list = ref<RouteRule[]>([])
  async function load() {
    list.value = await api.listRoutes()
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
  return { list, load, create, update, remove }
})

export const useLogsStore = defineStore('logs', () => {
  const list = ref<LogEntry[]>([])
  const total = ref(0)
  const page = ref(1)
  const pageSize = ref(50)
  const protocol = ref<string | null>(null)
  const success = ref<boolean | null>(null)
  const search = ref('')

  async function load() {
    const res = await api.listLogs({
      page: page.value,
      page_size: pageSize.value,
      protocol: protocol.value,
      success: success.value,
      search: search.value,
    })
    list.value = res.list
    total.value = res.total
  }
  async function setPage(p: number) {
    page.value = p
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
  return { list, total, page, pageSize, protocol, success, search, load, setPage, setFilter, clearAll, clearExpired }
})

export const useUsageStore = defineStore('usage', () => {
  const totals = ref<UsageTotals | null>(null)
  const daily = ref<UsageDailyPoint[]>([])
  const byModel = ref<BreakdownRow[]>([])
  const byProvider = ref<BreakdownRow[]>([])
  async function load() {
    ;[totals.value, daily.value, byModel.value, byProvider.value] = await Promise.all([
      api.usageTotals(),
      api.usageDaily(7),
      api.usageByModel(),
      api.usageByProvider(),
    ])
  }
  return { totals, daily, byModel, byProvider, load }
})

export const useSettingsStore = defineStore('settings', () => {
  const data = ref<Settings | null>(null)
  async function load() {
    data.value = await api.getSettings()
  }
  async function update(patch: Settings) {
    await api.updateSettings(patch)
    data.value = { ...patch }
  }
  return { data, load, update }
})
