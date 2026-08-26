import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { Provider } from '../api'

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
