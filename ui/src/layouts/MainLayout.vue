<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, watch } from 'vue'
import { useRouter, useRoute, RouterView } from 'vue-router'
import { NLayoutContent, NButton, NTooltip, NIcon, NDropdown } from 'naive-ui'
import {
  MoonOutline, SunnyOutline, RemoveOutline, ExpandOutline, ContractOutline, CloseOutline, ChevronDownOutline,
} from '@vicons/ionicons5'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauri, isMac } from '../api'
import { checkGatewayHealth } from '../api'
import { useSettingsStore } from '../stores'
import { useTheme } from '../composables/useTheme'

const router = useRouter()
const route = useRoute()
const settings = useSettingsStore()
const { isDark, toggle: toggleTheme } = useTheme()
const liveAddr = computed(() => {
  const d = settings.data
  return d ? `${d.listen_host}:${d.port}` : '127.0.0.1:8787'
})

// ===== 头部状态灯：定时探活网关 /health，反映此刻是否在跑 =====
type HealthState = 'online' | 'checking' | 'offline' | 'preview'
const health = ref<HealthState>(isTauri ? 'checking' : 'preview')
const healthText = computed(() => ({
  online: '运行中', checking: '检查中', offline: '离线', preview: '预览模式',
}[health.value]))

let timer: ReturnType<typeof setInterval> | undefined
let probing = false
let booted = false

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
  if (timer) { clearInterval(timer); timer = undefined }
}
function handleVisibility() {
  if (document.hidden) {
    stopPolling()
  } else if (booted && isTauri) {
    probe(true)
    startPolling()
  }
}

// ===== 顶导航：主链接 + 系统下拉（路由 meta 驱动，顺序 概览→接入→数据） =====
const SECTION_ORDER: Array<{ key: string; order: number }> = [
  { key: 'overview', order: 0 },
  { key: 'config', order: 1 },
  { key: 'data', order: 2 },
]
const sectionRank = (s?: string) => SECTION_ORDER.find((x) => x.key === s)?.order ?? 0

const navLinks = computed(() =>
  router
    .getRoutes()
    .filter((r) => r.meta?.title && r.meta?.section && r.meta!.section !== 'system')
    .sort((a, b) =>
      sectionRank(a.meta!.section as string) - sectionRank(b.meta!.section as string) ||
      ((a.meta!.order ?? 0) as number) - ((b.meta!.order ?? 0) as number),
    )
    .map((r) => ({ path: r.path, title: r.meta!.title as string })),
)
const systemOptions = computed(() =>
  router
    .getRoutes()
    .filter((r) => r.meta?.title && r.meta?.section === 'system')
    .sort((a, b) => ((a.meta!.order ?? 0) as number) - ((b.meta!.order ?? 0) as number))
    .map((r) => ({ label: r.meta!.title as string, key: r.path })),
)
function isActive(path: string) {
  return route.path === path
}
const systemActive = computed(() => route.meta?.section === 'system')
function onSelect(path: string) {
  router.push(path)
}

// ===== 窗口控制：仅 Tauri 环境可用（独立 Vite 预览下隐藏，避免 IPC 报错） =====
const appWindow = isTauri ? getCurrentWindow() : null
const maximized = ref(false)
async function syncMaximized() {
  if (appWindow) maximized.value = await appWindow.isMaximized()
}
function handleMinimize() {
  appWindow?.minimize()
}
function handleToggleMaximize() {
  appWindow?.toggleMaximize()
}
function handleClose() {
  // close() → Rust 端隐藏到托盘（后台运行）
  appWindow?.close()
}
onMounted(async () => {
  await settings.load()
  if (!isTauri) {
    health.value = 'preview'
    return
  }
  syncMaximized()
  appWindow?.onResized(syncMaximized)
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
</script>

<template>
  <div class="app-shell">
    <header class="topnav" data-tauri-drag-region>
      <div class="brand" :class="{ 'brand-mac': isMac && isTauri }">
        <img src="/favicon.svg" class="logo-img" alt="AIGateway" />
        <span class="logo-text">AIGateway</span>
      </div>

      <nav class="links">
        <a
          v-for="l in navLinks"
          :key="l.path"
          class="nl"
          :class="{ on: isActive(l.path) }"
          @click="router.push(l.path)"
        >{{ l.title }}</a>
        <NDropdown :options="systemOptions" trigger="click" @select="onSelect">
          <a class="nl sys" :class="{ on: systemActive }">
            系统 <NIcon :component="ChevronDownOutline" class="chev" />
          </a>
        </NDropdown>
      </nav>

      <div class="right">
        <div class="live">
          <span class="live-dot" :class="`live-dot--${health}`" />
          <span class="live-text">{{ healthText }}</span>
          <span class="live-addr mono">{{ liveAddr }}</span>
        </div>
        <NTooltip>
          <template #trigger>
            <NButton quaternary circle size="small" @click="toggleTheme">
              <template #icon>
                <NIcon :component="isDark ? SunnyOutline : MoonOutline" />
              </template>
            </NButton>
          </template>
          切换{{ isDark ? '亮色' : '暗色' }}主题
        </NTooltip>
        <template v-if="isTauri && !isMac">
          <div class="win-sep" />
          <NTooltip>
            <template #trigger>
              <NButton quaternary circle size="small" @click="handleMinimize">
                <template #icon><NIcon :component="RemoveOutline" /></template>
              </NButton>
            </template>
            最小化
          </NTooltip>
          <NTooltip>
            <template #trigger>
              <NButton quaternary circle size="small" @click="handleToggleMaximize">
                <template #icon><NIcon :component="maximized ? ContractOutline : ExpandOutline" /></template>
              </NButton>
            </template>
            {{ maximized ? '向下还原' : '最大化' }}
          </NTooltip>
          <NTooltip>
            <template #trigger>
              <NButton quaternary circle size="small" class="win-close" @click="handleClose">
                <template #icon><NIcon :component="CloseOutline" /></template>
              </NButton>
            </template>
            关闭（隐藏到托盘）
          </NTooltip>
        </template>
      </div>
    </header>

    <NLayoutContent class="content" :native-scrollbar="false" content-style="padding: 20px;">
      <RouterView />
    </NLayoutContent>
  </div>
</template>

<style scoped>
/* 顶导航：整条可拖拽窗口；macOS 让出左上角 traffic lights */
.topnav {
  height: 46px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 18px;
  padding: 0 20px;
  border-bottom: 1px solid var(--border-hairline);
  background: var(--surface-elevated);
  -webkit-user-select: none;
  user-select: none;
  overflow: hidden;
}
.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  font-weight: 700;
  font-size: 14.5px;
  color: var(--text-strong);
  flex: none;
}
.brand-mac {
  padding-left: 86px;
}
.logo-img {
  width: 24px;
  height: 24px;
  border-radius: 6px;
}
.logo-text {
  letter-spacing: 0.3px;
}
.links {
  display: flex;
  align-items: center;
  gap: 2px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.links::-webkit-scrollbar {
  display: none;
}
.nl {
  font-size: 13px;
  color: var(--text-muted);
  padding: 6px 12px;
  border-radius: var(--radius-control);
  cursor: pointer;
  white-space: nowrap;
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  transition: color 0.12s ease, background 0.12s ease;
}
.nl:hover {
  color: var(--text-default);
  background: var(--surface-1);
}
.nl.on {
  color: var(--accent);
  background: var(--accent-tint);
  font-weight: 600;
}
.chev {
  font-size: 12px;
  opacity: 0.7;
}
.right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 10px;
  flex: none;
}
.live {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
}
.live-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-faint);
}
.live-dot--online {
  background: var(--success);
  box-shadow: 0 0 6px var(--success);
}
.live-dot--checking {
  background: var(--warning);
  animation: pulse-warning 1.6s infinite;
}
.live-dot--offline {
  background: var(--error);
  opacity: 0.85;
}
.live-dot--preview {
  background: var(--info);
  opacity: 0.7;
}
.live-addr {
  color: var(--text-faint);
}
@keyframes pulse-warning {
  0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--warning) 50%, transparent); }
  70% { box-shadow: 0 0 0 6px transparent; }
  100% { box-shadow: 0 0 0 0 transparent; }
}
.win-sep {
  width: 1px;
  height: 16px;
  background: var(--border-subtle);
}
.win-close:hover :deep(.n-icon) {
  color: var(--error);
}
.content {
  flex: 1;
  min-height: 0;
}
/* 外层描边，弥补去掉系统装饰后丢失的窗口边界 */
.app-shell {
  height: 100vh;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border-subtle);
  overflow: hidden;
}
</style>
