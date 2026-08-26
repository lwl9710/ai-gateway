import { defineStore } from 'pinia'
import { ref, shallowRef } from 'vue'
import * as api from '../api'
import type { LogEntry } from '../api'

export const useLogsStore = defineStore('logs', () => {
  // shallowRef:行对象只读展示、每次整体替换,不做深层响应式代理,省掉表格逐单元格取值时的 proxy 开销
  const list = shallowRef<LogEntry[]>([])
  const total = ref(0)
  const loading = ref(false)
  const page = ref(1)
  const pageSize = ref(50)
  const protocol = ref<string | null>(null)
  const success = ref<boolean | null>(null)
  const search = ref('')
  let loadSeq = 0

  // silent:已有数据时的筛选 / 翻页不闪 loading 遮罩,旧数据保留至新数据到达(本地查询毫秒级,遮罩纯闪烁噪声);
  // 无论是否 silent,收尾时若仍是最新一次请求都把 loading 落回 false,避免静默与非静默交错时卡住转圈
  async function load(opts?: { silent?: boolean }) {
    const seq = ++loadSeq
    if (!(opts?.silent && list.value.length > 0)) loading.value = true
    try {
      const res = await api.listLogs({
        page: page.value,
        pageSize: pageSize.value,
        protocol: protocol.value,
        success: success.value,
        search: search.value,
      })
      // 并发保护:翻页 / 改条数 / NPagination 补发 update:page 会触发多个 load,
      // 只采纳最新一次的结果,过时响应直接丢弃,避免覆盖导致 page 反复跳(闪烁)
      if (seq !== loadSeq) return
      list.value = res.list
      total.value = res.total
      // 越界保护:改每页条数 / 删除数据后,当前页可能超出总页数,回退到第 1 页
      if (page.value > 1 && res.list.length === 0 && res.total > 0) {
        page.value = 1
        await load(opts)
      }
    } finally {
      if (seq === loadSeq) loading.value = false
    }
  }
  async function setPage(p: number) {
    page.value = p
    await load({ silent: true })
  }
  async function setPageSize(s: number) {
    pageSize.value = s
    page.value = 1
    await load({ silent: true })
  }
  async function setFilter(f: { protocol?: string | null; success?: boolean | null; search?: string }) {
    if (f.protocol !== undefined) protocol.value = f.protocol
    if (f.success !== undefined) success.value = f.success
    if (f.search !== undefined) search.value = f.search
    page.value = 1
    await load({ silent: true })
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
