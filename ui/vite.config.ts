import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

// 原型阶段：纯前端 + 模拟数据，独立可跑，不依赖 Tauri/Rust。
export default defineConfig({
  plugins: [vue(), tailwindcss()],
  server: {
    // strictPort：5174 被残留进程占用时报错退出而不是静默换端口——
    // tauri devUrl 固定指向 5174，一旦 vite 漂移到 5175+，窗口将永远
    // 加载旧服务器的旧代码（曾导致「改了没效果」的排查事故）
    port: 5174,
    strictPort: true,
  },
})
