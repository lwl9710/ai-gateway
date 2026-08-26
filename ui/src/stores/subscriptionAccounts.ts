import { defineStore } from 'pinia'
import { ref } from 'vue'
import * as api from '../api'
import type { SubscriptionAccount, SubscriptionUsageResult } from '../api'

export const useSubscriptionAccountsStore = defineStore('subscriptionAccounts', () => {
  const list = ref<SubscriptionAccount[]>([])
  const loading = ref(false)
  async function load() {
    loading.value = true
    try {
      list.value = await api.listSubscriptionAccounts()
    } finally {
      loading.value = false
    }
  }
  async function create(
    platform: string,
    label: string,
    credential: string,
    meta: Record<string, string>,
    isDefault: boolean,
  ) {
    await api.addSubscriptionAccount(platform, label, credential, meta, isDefault)
    await load()
  }
  async function update(
    id: string,
    label: string,
    credential: string | null,
    meta: Record<string, string>,
    isDefault: boolean,
  ) {
    await api.updateSubscriptionAccount(id, label, credential, meta, isDefault)
    await load()
  }
  async function remove(id: string) {
    await api.deleteSubscriptionAccount(id)
    await load()
  }
  async function setDefault(id: string) {
    await api.setDefaultSubscriptionAccount(id)
    await load()
  }
  // 查询单账号用量：用量返回后就地 patch 该账号的 last_* 字段，不整表重载；
  // 失败时保留旧用量快照（与后端 COALESCE 保留语义一致），只更新错误信息
  async function queryUsage(id: string): Promise<SubscriptionUsageResult> {
    const res = await api.querySubscriptionUsage(id)
    const idx = list.value.findIndex((a) => a.id === id)
    if (idx >= 0) {
      const a = list.value[idx]
      const now = Math.floor(Date.now() / 1000)
      // 失败时 last_query_at 也保留旧值（与后端一致）：它是倒计时的折算基准，
      // 刷成失败时刻会让旧快照的 reset_in_sec 少扣失败间隔、倒计时偏长；
      // "hhmm 更新"随之表达"数据更新于"（上次成功），失败态由 NAlert 呈现
      list.value[idx] = {
        ...a,
        last_query_at: res.success ? now : a.last_query_at,
        last_query_ok: res.success,
        last_error: res.success ? null : res.reason,
        last_data: res.success ? res.data : a.last_data,
        last_groups: res.success ? res.groups : a.last_groups,
        last_extra: res.success ? res.extra : a.last_extra,
      }
    }
    return res
  }
  return { list, loading, load, create, update, remove, setDefault, queryUsage }
})
