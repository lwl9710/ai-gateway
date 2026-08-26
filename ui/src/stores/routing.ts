import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { RouteRule } from '../api'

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
