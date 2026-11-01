import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath, URL } from 'node:url'

// The admin screen of the AI-Router (ai-router-admin-2026-11-01.md).
//
// The router serves the built files under /ui/ (router/src/admin_ui.rs), with
// a policy that lets the page run its own scripts and nothing else's, so the
// build writes no inline script (the page is the one index.html and its
// files).
//
// The shared pieces (the dropdown, the dialog layer, the shortcut and theme
// providers, the stylesheet, the words) come from `@rag-system/ui-kit`, and
// the types the Rust tests write (the endpoint rows, the arbiter's snapshot,
// the AI settings) from `@rag-system/ai-types`. What is still read from the
// web app's source (`@rag-web`) is what the web app owns until step C5 takes
// the endpoint screen out of it: the row editor
// (`components/Config/AiBackends`), `types/config` and the words of that
// editor. A file there asks for `react` and the rest of the libraries the two
// apps both have, from its own node_modules: `dedupe` makes both ask this
// app's, or the page would have two Reacts.
const ragWeb = fileURLToPath(new URL('../frontend-web/src', import.meta.url))

export default defineConfig({
  base: '/ui/',
  plugins: [react()],
  resolve: {
    alias: { '@rag-web': ragWeb },
    dedupe: ['react', 'react-dom', 'react-i18next', 'i18next', 'lucide-react'],
  },
  server: {
    fs: { allow: ['..'] },
    // The dev server calls an AI-Router that is running: AI_ROUTER_URL, or the
    // address the docs use.
    proxy: {
      '/admin': process.env.AI_ROUTER_URL ?? 'http://127.0.0.1:8700',
      '/healthz': process.env.AI_ROUTER_URL ?? 'http://127.0.0.1:8700',
    },
  },
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false },
  // vite.config.ts and the plugin cache are written where the packages were
  // installed by someone else (the container's user): keep Vite's cache out of
  // node_modules, as the web app's build does.
  cacheDir: process.env.XDG_CACHE_HOME ? `${process.env.XDG_CACHE_HOME}/ai-router-admin-vite` : 'node_modules/.vite',
})
