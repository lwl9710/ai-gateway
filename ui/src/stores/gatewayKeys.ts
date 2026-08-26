import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { GatewayKey } from '../api'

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
