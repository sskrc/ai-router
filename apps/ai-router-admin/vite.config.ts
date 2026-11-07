import fs from 'node:fs'
import { createRequire } from 'node:module'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'

// The admin screen of the AI-Router (ai-router-admin-2026-11-01.md).
//
// The router serves the built files under /ui/ (router/src/admin_ui.rs), with
// a policy that lets the page run its own scripts and nothing else's, so the
// build writes no inline script (the page is the one index.html and its
// files).
//
// The shared pieces (the dropdown, the dialog layer, the shortcut and theme
// providers, the stylesheet, the words) come from `@sskrc/ui-kit`, and
// the types the Rust tests write (the endpoint rows, the arbiter's snapshot,
// the AI settings) from `@sskrc/ai-router-types`. The row editor and its words
// are this app's own (`src/screens/endpoints/editor`, `src/locales`): it reads
// no file of the web app.
//
// Both packages are read as source: the AI types from this workspace's
// apps/ai-types, the kit from its Release's tarball (a repository of its own,
// which pnpm installs under the workspace's node_modules from vendor/:
// ui-kit-assets.manifest.json). Both ask for `react` and the rest of the
// libraries this app has too: `dedupe` makes both ask this app's, or the page
// would have two Reacts. Both are inside the workspace root, which Vite lets
// the dev server read by default (`server.fs.allow`), so nothing is allowed
// beyond that.
// The script that stamps the theme before the first paint is the kit's
// (its assets/theme-init.js), read through the package's `exports`
// table and served next to the page (`/ui/theme-init.js`, where index.html asks
// for it). No copy is kept in this app: the build writes it into `dist/`, the dev
// server answers for it. It stays a file and not an inline script for the
// router's policy (`script-src 'self'`).
const themeInitPlugin = (): Plugin => {
  const read = () => fs.readFileSync(createRequire(import.meta.url).resolve('@sskrc/ui-kit/assets/theme-init.js'))
  let base = '/'
  return {
    name: 'theme-init',
    configResolved(config) {
      base = config.base
    },
    configureServer(server) {
      // A plugin's middleware runs before the dev server takes the base off the URL.
      server.middlewares.use((req, res, next) => {
        if ((req.url ?? '').split('?')[0] !== `${base}theme-init.js`) {
          next()
          return
        }
        res.setHeader('Content-Type', 'text/javascript')
        res.end(read())
      })
    },
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: 'theme-init.js', source: read() })
    },
  }
}

export default defineConfig({
  base: '/ui/',
  plugins: [react(), themeInitPlugin()],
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
