import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

export default defineConfig({
  base: '/beta/',
  plugins: [react()],
  server: {
    proxy: {
      '/admin': process.env.AI_ROUTER_URL ?? 'http://127.0.0.1:8700',
      '/healthz': process.env.AI_ROUTER_URL ?? 'http://127.0.0.1:8700',
    },
  },
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false },
  cacheDir: process.env.XDG_CACHE_HOME ? `${process.env.XDG_CACHE_HOME}/ai-router-admin-beta-vite` : 'node_modules/.vite',
})
