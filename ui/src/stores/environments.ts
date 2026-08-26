import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { Environment } from '../api'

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
