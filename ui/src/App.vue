<script setup lang="ts">
import { computed, ref } from 'vue'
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

const isDark = ref(true)
const theme = computed(() => (isDark.value ? darkTheme : null))
const themeOverrides: GlobalThemeOverrides = {
  common: { borderRadius: '8px' },
}
function toggleTheme() {
  isDark.value = !isDark.value
}
</script>

<template>
  <NConfigProvider
    :theme="theme"
    :theme-overrides="themeOverrides"
    :locale="zhCN"
    :date-locale="dateZhCN"
  >
    <NLoadingBarProvider>
      <NDialogProvider>
        <NNotificationProvider>
          <NMessageProvider>
            <MainLayout :is-dark="isDark" @toggle-theme="toggleTheme" />
          </NMessageProvider>
        </NNotificationProvider>
      </NDialogProvider>
    </NLoadingBarProvider>
  </NConfigProvider>
</template>
