<script setup lang="ts">
import { computed, h, type Component } from 'vue'
import { useRouter, useRoute, RouterView } from 'vue-router'
import {
  NLayout,
  NLayoutSider,
  NLayoutHeader,
  NLayoutContent,
  NMenu,
  NButton,
  NSpace,
  NTag,
  NTooltip,
  NIcon,
  type MenuOption,
} from 'naive-ui'
import {
  SpeedometerOutline,
  ServerOutline,
  KeyOutline,
  GitBranchOutline,
  DocumentTextOutline,
  BarChartOutline,
  SettingsOutline,
  MoonOutline,
  SunnyOutline,
  ShieldCheckmarkOutline,
  PulseOutline,
} from '@vicons/ionicons5'

const props = defineProps<{ isDark: boolean }>()
const emit = defineEmits<{ toggleTheme: [] }>()

const router = useRouter()
const route = useRoute()

const iconMap: Record<string, Component> = {
  SpeedometerOutline,
  ServerOutline,
  KeyOutline,
  GitBranchOutline,
  DocumentTextOutline,
  BarChartOutline,
  SettingsOutline,
}

function renderIcon(name: string) {
  return () => h(NIcon, null, { default: () => h(iconMap[name]) })
}

const menuOptions = computed<MenuOption[]>(() =>
  router
    .getRoutes()
    .filter((r) => r.meta?.title)
    .map((r) => ({
      label: r.meta!.title as string,
      key: r.path,
      icon: r.meta!.icon ? renderIcon(r.meta!.icon as string) : undefined,
    })),
)

const activeKey = computed(() => route.path)
const currentTitle = computed(() => (route.meta?.title as string) ?? '')

function handleSelect(key: string) {
  router.push(key)
}

// 主题感知的 CSS 变量，注入到内容区，供所有页面复用（解决亮色下发虚灰底问题）
const themeVars = computed(() => {
  const dark = props.isDark
  return {
    '--surface-1': dark ? 'rgba(255,255,255,0.05)' : 'rgba(15,23,42,0.045)',
    '--surface-2': dark ? 'rgba(255,255,255,0.10)' : 'rgba(15,23,42,0.075)',
    '--border-subtle': dark ? 'rgba(255,255,255,0.10)' : 'rgba(15,23,42,0.10)',
    '--accent': '#5b8def',
    '--accent-tint': dark ? 'rgba(91,141,239,0.18)' : 'rgba(91,141,239,0.10)',
    '--accent-tint-strong': dark ? 'rgba(91,141,239,0.32)' : 'rgba(91,141,239,0.22)',
    '--text-muted': dark ? 'rgba(255,255,255,0.55)' : 'rgba(15,23,42,0.55)',
    '--text-faint': dark ? 'rgba(255,255,255,0.40)' : 'rgba(15,23,42,0.42)',
    '--shadow-chip': dark ? 'none' : '0 1px 2px rgba(15,23,42,0.05)',
    '--card-shadow': dark ? '0 1px 3px rgba(0,0,0,0.30)' : '0 1px 3px rgba(15,23,42,0.06)',
  } as Record<string, string>
})
</script>

<template>
  <NLayout has-sider style="height: 100vh">
    <NLayoutSider
      bordered
      :width="224"
      :collapsed-width="64"
      show-trigger="bar"
      collapse-mode="width"
    >
      <div class="logo">
        <NIcon size="22" :component="PulseOutline" color="#5b8def" />
        <span class="logo-text">AI&nbsp;Gateway</span>
      </div>
      <NMenu
        :options="menuOptions"
        :value="activeKey"
        :indent="18"
        :collapsed-width="64"
        :collapsed-icon-size="20"
        @update:value="handleSelect"
      />
      <div class="sider-footer">
        <NIcon :component="ShieldCheckmarkOutline" />
        <span>仅监听本机 · v0.1 原型</span>
      </div>
    </NLayoutSider>

    <NLayout>
      <NLayoutHeader bordered class="header">
        <div class="header-title">{{ currentTitle }}</div>
        <NSpace align="center" :size="12">
          <NTag type="success" size="small" round :bordered="false">
            <template #icon>
              <NIcon :component="PulseOutline" />
            </template>
            运行中 · 127.0.0.1:8787
          </NTag>
          <NTooltip>
            <template #trigger>
              <NButton quaternary circle @click="emit('toggleTheme')">
                <template #icon>
                  <NIcon :component="isDark ? SunnyOutline : MoonOutline" />
                </template>
              </NButton>
            </template>
            切换{{ isDark ? '亮色' : '暗色' }}主题
          </NTooltip>
        </NSpace>
      </NLayoutHeader>

      <NLayoutContent class="content" :native-scrollbar="false" :style="themeVars">
        <RouterView />
      </NLayoutContent>
    </NLayout>
  </NLayout>
</template>

<style scoped>
.logo {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 56px;
  padding: 0 18px;
  font-weight: 700;
  font-size: 16px;
}
.logo-text {
  letter-spacing: 0.5px;
}
.sider-footer {
  padding: 14px 18px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  opacity: 0.5;
}
.header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 24px;
  height: 56px;
}
.header-title {
  font-size: 16px;
  font-weight: 600;
}
.content {
  padding: 24px;
}
</style>
