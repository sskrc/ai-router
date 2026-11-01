import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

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
// the AI settings) from `@rag-system/ai-types`. The row editor and its words
// are this app's own (`src/screens/endpoints/editor`, `src/locales`): it reads
// no file of the web app.
//
// Both packages are read as source, from their own folders, and ask for
// `react` and the rest of the libraries this app has too, from their own
// node_modules: `dedupe` makes both ask this app's, or the page would have
// two Reacts. Their folders are inside the workspace root, which Vite lets
// the dev server read by default (`server.fs.allow`), so nothing is allowed
// beyond that.
export default defineConfig({
  base: '/ui/',
  plugins: [react()],
  resolve: {
    dedupe: ['react', 'react-dom', 'react-i18next', 'i18next', 'lucide-react'],
  },
  server: {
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
