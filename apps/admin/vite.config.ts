import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  plugins: [vue(), tailwindcss()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    host: '0.0.0.0',
    port: 5273,
    // 关掉 disk cache：WSL2 + 网络盘场景 Chrome 偶发 ERR_CACHE_READ_FAILURE，
    // dev 阶段不要缓存反正本来就是热更新，根上规避问题。
    headers: {
      'Cache-Control': 'no-store',
    },
    proxy: {
      '/api': {
        target: 'http://localhost:18090',
        changeOrigin: true,
        proxyTimeout: 120000,
        timeout: 120000,
      },
      '/excalidraw': {
        target: 'http://localhost:5274',
        changeOrigin: true,
      },
      // OpenPencil 设计子应用：vendored 静态 dist 由 backend(nest_service /openpencil) 托管，
      // 故代理到 backend(18090) 而非独立 dev server（与 excalidraw 不同）。
      '/openpencil': {
        target: 'http://localhost:18090',
        changeOrigin: true,
      },
    },
  },
})
