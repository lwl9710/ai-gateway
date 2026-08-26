import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { Settings } from '../api'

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
