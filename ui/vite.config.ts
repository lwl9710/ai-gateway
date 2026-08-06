import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 原型阶段：纯前端 + 模拟数据，独立可跑，不依赖 Tauri/Rust。
export default defineConfig({
  plugins: [vue()],
  server: {
    port: 5174,
    open: true,
  },
})
