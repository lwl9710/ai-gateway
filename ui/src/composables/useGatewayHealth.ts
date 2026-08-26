import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { checkGatewayHealth, isTauri } from '../api'
import { useSettingsStore } from '../stores'

/**
 * 网关探活：顶栏状态灯的完整逻辑（轮询 / 可见性联动 / 间隔热更新）。
 * 自 MainLayout 抽离，行为与原实现一致。当前唯一挂载方是应用壳；
 * 其他页面只需读状态时，应复用本 composable 返回的响应式值。
 */
export type GatewayHealthState = 'online' | 'checking' | 'offline' | 'preview'

const health = ref<GatewayHealthState>(isTauri ? 'checking' : 'preview')

let timer: ReturnType<typeof setInterval> | undefined
let probing = false
let booted = false

export function useGatewayHealth() {
  const settings = useSettingsStore()

  const healthText = computed(
    () =>
      ({
        online: '运行中',
        checking: '检查中',
        offline: '离线',
        preview: '预览模式',
      })[health.value],
  )

  // 监听地址展示：设置未加载时回落默认值
  const liveAddr = computed(() => {
    const d = settings.data
    return d ? `${d.listen_host}:${d.port}` : '127.0.0.1:8787'
  })

  async function probe(forceChecking: boolean) {
    if (probing) return
    probing = true
    try {
      // 仅在「强制(首次/重连/间隔变更)」或「当前离线」时显检查中态；在线稳态 tick 静默探测不闪黄。
      if (forceChecking || health.value === 'offline') health.value = 'checking'
      const ok = await checkGatewayHealth()
      health.value = ok ? 'online' : 'offline'
    } catch {
      health.value = 'offline'
    } finally {
      probing = false
    }
  }

  function currentIntervalMs() {
    return Math.max(1, settings.data?.health_check_interval_secs ?? 30) * 1000
  }

  function startPolling() {
    stopPolling()
    timer = setInterval(() => probe(false), currentIntervalMs())
  }

  function stopPolling() {
    if (timer) {
      clearInterval(timer)
      timer = undefined
    }
  }

  function handleVisibility() {
    if (document.hidden) {
      stopPolling()
    } else if (booted && isTauri) {
      probe(true)
      startPolling()
    }
  }

  onMounted(async () => {
    // settings 失败不阻断启动链：探活不依赖它（仅间隔取值用它），
    // 否则状态灯永久卡「检查中」、轮询与可见性联动都不会启动
    await settings.load().catch(() => {})
    if (!isTauri) {
      health.value = 'preview'
      return
    }
    // 启动状态灯探活：立即探一次 → 按间隔轮询；标签页可见性联动
    await probe(true)
    startPolling()
    booted = true
    document.addEventListener('visibilitychange', handleVisibility)
  })

  // 探活间隔随设置变更即时生效（booted 守卫，避免初始 load 从 null→对象误触）
  watch(
    () => settings.data?.health_check_interval_secs,
    () => {
      if (!booted || !isTauri) return
      probe(true)
      startPolling()
    },
  )

  onBeforeUnmount(() => {
    stopPolling()
    document.removeEventListener('visibilitychange', handleVisibility)
  })

  return { health, healthText, liveAddr }
}
