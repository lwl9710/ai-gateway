<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { useRouter, useRoute, RouterView } from 'vue-router'
import { NLayoutContent, NTooltip, NIcon, NDropdown } from 'naive-ui'
import {
  MoonOutline, SunnyOutline, RemoveOutline, ExpandOutline, ContractOutline, CloseOutline, ChevronDownOutline,
} from '@vicons/ionicons5'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauri, isMac } from '../api'
import { useGatewayHealth } from '../composables/useGatewayHealth'
import { useTheme } from '../composables/useTheme'

const router = useRouter()
const route = useRoute()
const { health, healthText, liveAddr } = useGatewayHealth()
const { isDark, toggle: toggleTheme } = useTheme()

// ===== 顶导航：主链接（分组间加分隔线）+ 系统下拉（路由 meta 驱动，顺序 概览→接入→数据） =====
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
    .map((r) => ({ path: r.path, title: r.meta!.title as string, section: r.meta!.section as string })),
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
onMounted(() => {
  if (!isTauri) return
  syncMaximized()
  appWindow?.onResized(syncMaximized)
})
</script>

<template>
  <!-- 极光光晕层（样式在 global.css）：fixed 铺满，内容区之下 -->
  <div class="aurora" aria-hidden="true"><i class="g1" /><i class="g2" /><i class="g3" /></div>

  <div class="app-shell">
    <header class="topnav" data-tauri-drag-region>
      <div class="brand" :class="{ 'brand-mac': isMac && isTauri }">
        <img src="/favicon.svg" class="logo-img" alt="AIGateway" />
        <span class="logo-text">AIGateway</span>
      </div>

      <nav class="links">
        <template v-for="(l, i) in navLinks" :key="l.path">
          <span v-if="i > 0 && navLinks[i - 1].section !== l.section" class="nav-sep" />
          <a class="nl" :class="{ on: isActive(l.path) }" @click="router.push(l.path)">{{ l.title }}</a>
        </template>
        <span class="nav-sep" />
        <NDropdown :options="systemOptions" trigger="click" @select="onSelect">
          <a class="nl sys" :class="{ on: systemActive }">
            系统 <NIcon :component="ChevronDownOutline" class="chev" />
          </a>
        </NDropdown>
      </nav>

      <div class="right">
        <div class="status-capsule">
          <span class="live-dot" :class="`live-dot--${health}`" />
          <span class="live-text">{{ healthText }}</span>
          <span class="live-addr mono">{{ liveAddr }}</span>
        </div>
        <NTooltip>
          <template #trigger>
            <button class="icon-btn" @click="toggleTheme">
              <NIcon :component="isDark ? SunnyOutline : MoonOutline" :size="16" />
            </button>
          </template>
          切换{{ isDark ? '亮色' : '暗色' }}主题
        </NTooltip>
        <template v-if="isTauri && !isMac">
          <div class="win-sep" />
          <NTooltip>
            <template #trigger>
              <button class="icon-btn" title="最小化" @click="handleMinimize">
                <NIcon :component="RemoveOutline" :size="15" />
              </button>
            </template>
            最小化
          </NTooltip>
          <NTooltip>
            <template #trigger>
              <button class="icon-btn" :title="maximized ? '向下还原' : '最大化'" @click="handleToggleMaximize">
                <NIcon :component="maximized ? ContractOutline : ExpandOutline" :size="14" />
              </button>
            </template>
            {{ maximized ? '向下还原' : '最大化' }}
          </NTooltip>
          <NTooltip>
            <template #trigger>
              <button class="icon-btn win-close" title="关闭（隐藏到托盘）" @click="handleClose">
                <NIcon :component="CloseOutline" :size="14" />
              </button>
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
/* 顶导航：玻璃表面（半透明 + blur），极光从底下透出；整条可拖拽窗口。
   macOS 让出左上角 traffic lights。 */
.topnav {
  position: relative;
  height: 52px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 18px;
  padding: 0 20px;
  /* 玻璃底 + 极光同源淡彩晕染：顶栏不再是一块孤立的白色/深灰条，
     而是主题光晕的延伸；backdrop-blur 把透出的极光揉成柔光 */
  background:
    linear-gradient(
      105deg,
      color-mix(in srgb, var(--glow-a) 80%, transparent) 0%,
      transparent 38%,
      transparent 62%,
      color-mix(in srgb, var(--glow-b) 65%, transparent) 100%
    ),
    var(--glass-bg-strong);
  -webkit-backdrop-filter: blur(22px) saturate(1.6);
  backdrop-filter: blur(22px) saturate(1.6);
  border-bottom: 1px solid var(--glass-border);
  /* 玻璃上缘高光 + 收紧的贴身投影（原卡片阴影在通栏下会糊出灰带） */
  box-shadow: var(--glass-highlight), var(--shadow-nav-bar);
  -webkit-user-select: none;
  user-select: none;
  overflow: hidden;
}
/* 下缘折射光线：随主题色渐隐的细线，压在 hairline 边框上 */
.topnav::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 1px;
  background: linear-gradient(
    90deg,
    transparent 6%,
    color-mix(in srgb, var(--accent) 40%, transparent) 50%,
    transparent 94%
  );
  opacity: 0.45;
  pointer-events: none;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  font-weight: 700;
  font-size: 14.5px;
  color: var(--text-strong);
  flex: none;
}
.brand-mac {
  padding-left: 86px;
}
.logo-img {
  width: 26px;
  height: 26px;
  border-radius: 7px;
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
/* 分组分隔线 */
.nav-sep {
  width: 1px;
  height: 16px;
  background: var(--border-hairline);
  margin: 0 6px;
  flex: none;
}
.nl {
  font-size: 13px;
  color: var(--text-muted);
  padding: 6px 11px;
  border-radius: 9px;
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
  background: var(--hover-wash);
}
.nl.on {
  color: var(--accent);
  background: var(--accent-tint);
  font-weight: 600;
  box-shadow: inset 0 1px 0 color-mix(in srgb, var(--accent) 14%, transparent);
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

/* 网关状态胶囊 */
.status-capsule {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
  padding: 5px 12px;
  border-radius: var(--radius-pill);
  border: 1px solid var(--glass-border);
  background: var(--glass-bg);
  box-shadow: var(--glass-highlight);
}
.live-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-faint);
  flex: none;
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
  font-size: 11px;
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
/* 窗口/主题按钮：30×30 圆角方幽灵钮（对齐原型） */
.icon-btn {
  width: 30px;
  height: 30px;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  transition: background 0.15s ease, color 0.15s ease;
}
.icon-btn:hover {
  background: var(--hover-wash);
  color: var(--text-default);
}
.icon-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.win-close:hover {
  background: var(--error-tint);
  color: var(--error);
}
.content {
  flex: 1;
  min-height: 0;
}
/* 外层描边，弥补去掉系统装饰后丢失的窗口边界；
   relative + z-index 抬到极光层之上 */
.app-shell {
  position: relative;
  z-index: 1;
  height: 100vh;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border-subtle);
  overflow: hidden;
}
</style>
