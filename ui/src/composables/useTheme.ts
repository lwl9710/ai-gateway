import { ref } from 'vue'

// 主题单例：亮 / 暗双主题（方案 27 令牌）。App.vue 订阅写 <html data-theme> 与
// naive-ui 主题；图表等 canvas 场景读 isDark 取调色板（canvas 吃不到 CSS 变量）。
// 持久化 localStorage；?theme=dark|light URL 参数可临时覆盖（预览 / 截图调试用）。
const THEME_KEY = 'ai-gateway:theme'

function loadTheme(): boolean {
  const q = new URLSearchParams(location.search).get('theme')
  const saved = q ?? localStorage.getItem(THEME_KEY)
  return saved === 'dark' // 默认亮色
}

const isDark = ref(loadTheme())

function setDark(v: boolean) {
  isDark.value = v
  localStorage.setItem(THEME_KEY, v ? 'dark' : 'light')
}

export function useTheme() {
  return {
    isDark,
    setDark,
    toggle: () => setDark(!isDark.value),
  }
}

// 图表调色板：与 global.css 双主题令牌同源（hex 直填，canvas 无法用 CSS 变量）
export function useChartTheme() {
  const { isDark: dark } = useTheme()
  const palette = () =>
    dark.value
      ? {
          text: '#eef3f8',
          text2: '#cdd6e0',
          muted: '#6b7684',
          axis: '#1d2530',
          split: '#161d27',
          tooltipBg: '#161d27',
          tooltipBorder: '#232b36',
          surface: '#111620',
          accent: '#38bdf8',
          areaFrom: 'rgba(56, 189, 248, 0.22)',
          areaTo: 'rgba(56, 189, 248, 0)',
        }
      : {
          text: '#0f1c2b',
          text2: '#3d4a57',
          muted: '#8593a3',
          axis: '#e2e8f0',
          split: '#eef2f7',
          tooltipBg: '#ffffff',
          tooltipBorder: '#e2e8f0',
          surface: '#ffffff',
          accent: '#0284c7',
          areaFrom: 'rgba(2, 132, 199, 0.15)',
          areaTo: 'rgba(2, 132, 199, 0)',
        }
  return { dark, palette }
}
