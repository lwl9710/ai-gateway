<script setup lang="ts">
import { computed, watch } from 'vue'
import {
  NConfigProvider,
  NMessageProvider,
  NDialogProvider,
  NNotificationProvider,
  NLoadingBarProvider,
  darkTheme,
  zhCN,
  dateZhCN,
  type GlobalThemeOverrides,
} from 'naive-ui'
import MainLayout from './layouts/MainLayout.vue'
import { useTheme } from './composables/useTheme'

const { isDark } = useTheme()
const theme = computed(() => (isDark.value ? darkTheme : null))

const FONT =
  "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', Roboto, Helvetica, Arial, sans-serif"

// 驱动 global.css 的 [data-theme] 令牌切换（immediate：setup 阶段即写入）
watch(
  isDark,
  (v) => {
    document.documentElement.dataset.theme = v ? 'dark' : 'light'
  },
  { immediate: true },
)

// 与 global.css 27 双主题令牌同源的 naive-ui 覆盖
function buildOverrides(dark: boolean): GlobalThemeOverrides {
  const accent = dark ? '#38bdf8' : '#0284c7'
  const accentHover = dark ? '#7dd3fc' : '#0369a1'
  return {
    common: {
      fontFamily: FONT,
      fontWeight: '400',
      fontWeightStrong: '600',
      borderRadius: '8px',
      borderRadiusSmall: '6px',
      primaryColor: accent,
      primaryColorHover: accentHover,
      primaryColorPressed: accentHover,
      primaryColorSuppl: accentHover,
      borderColor: dark ? '#232b36' : '#dbe3ea',
      hoverColor: dark ? 'rgba(56,189,248,0.10)' : 'rgba(2,132,199,0.08)',
      actionColor: dark ? 'rgba(255,255,255,0.03)' : 'rgba(15,28,43,0.02)',
    },
    Layout: {
      color: dark ? '#111620' : '#ffffff',
      colorEmbedded: dark ? '#0c1017' : '#f2f5f8',
      borderColor: dark ? '#1d2530' : '#e2e8f0',
    },
    Card: {
      borderRadius: '12px',
      padding: '15px 18px',
      color: dark ? '#111620' : '#ffffff',
      colorEmbedded: dark ? '#161d27' : '#f1f5f9',
      borderColor: dark ? '#1d2530' : '#e2e8f0',
    },
    DataTable: {
      borderRadius: '8px',
      borderColor: dark ? '#1d2530' : '#e2e8f0',
      thColor: 'transparent',
      tdColorHover: dark ? 'rgba(255,255,255,0.04)' : 'rgba(15,28,43,0.03)',
      thTextColor: dark ? '#6b7684' : '#8593a3',
      tdTextColor: dark ? '#cdd6e0' : '#3d4a57',
      thFontWeight: '500',
      thPadding: '7px 10px',
      tdPadding: '6px 10px',
    },
    Button: {
      fontWeight: '500',
    },
    Tag: {
      borderRadius: '6px',
    },
    Input: {
      borderRadius: '8px',
    },
    InternalSelectMenu: {
      borderRadius: '8px',
    },
  }
}

const themeOverrides = computed(() => buildOverrides(isDark.value))
</script>

<template>
  <NConfigProvider :theme="theme" :theme-overrides="themeOverrides" :locale="zhCN" :date-locale="dateZhCN">
    <NLoadingBarProvider>
      <NDialogProvider>
        <NNotificationProvider>
          <NMessageProvider>
            <MainLayout />
          </NMessageProvider>
        </NNotificationProvider>
      </NDialogProvider>
    </NLoadingBarProvider>
  </NConfigProvider>
</template>
