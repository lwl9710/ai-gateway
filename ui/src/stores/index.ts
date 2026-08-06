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
  return { list, load, setKey, create, update, setEnabled, remove }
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
  async function load() {
    list.value = await api.listLogs(200)
  }
  return { list, load }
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
