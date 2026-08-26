import { ref } from 'vue'
import { LS_KEYS } from '../utils/storage'

// 主题单例：亮 / 暗双主题（玻璃拟态令牌）。App.vue 订阅写 <html data-theme> 与
// naive-ui 主题；图表等 canvas 场景读 isDark 取调色板（canvas 吃不到 CSS 变量）。
// 持久化 localStorage；?theme=dark|light URL 参数可临时覆盖（预览 / 截图调试用）。
const THEME_KEY = LS_KEYS.theme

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

// 图表调色板：与 global.css 双主题令牌同源（hex 直填，canvas 无法用 CSS 变量）。
// 玻璃底适配：surface 透明（卡片自带毛玻璃，实色会在图表上盖补丁）；
// 轴线/网格/描边改半透明发丝线，tooltip 保持实色（可读性优先，同弹层规则）。
export function useChartTheme() {
  const { isDark: dark } = useTheme()
  const palette = () =>
    dark.value
      ? {
          text: '#eef3f8',
          text2: '#cdd6e0',
          muted: '#9aa7b4',
          axis: 'rgba(255, 255, 255, 0.10)',
          split: 'rgba(255, 255, 255, 0.06)',
          tooltipBg: '#111824',
          tooltipBorder: 'rgba(255, 255, 255, 0.09)',
          surface: 'transparent',
          accent: '#38bdf8',
          areaFrom: 'rgba(56, 189, 248, 0.22)',
          areaTo: 'rgba(56, 189, 248, 0)',
        }
      : {
          text: '#0f1c2b',
          text2: '#3d4a57',
          muted: '#5b6b7a',
          axis: 'rgba(15, 28, 43, 0.10)',
          split: 'rgba(15, 28, 43, 0.05)',
          tooltipBg: '#ffffff',
          tooltipBorder: 'rgba(15, 28, 43, 0.10)',
          surface: 'transparent',
          accent: '#0284c7',
          areaFrom: 'rgba(2, 132, 199, 0.15)',
          areaTo: 'rgba(2, 132, 199, 0)',
        }
  return { dark, palette }
}
