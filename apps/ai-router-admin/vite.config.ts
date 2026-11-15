import fs from 'node:fs'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'

// The admin screen of the AI-Router (ai-router-admin-2026-11-01.md).
//
// The router serves the built files under /ui/ (router/src/admin_ui.rs), with
// a policy that lets the page run its own scripts and nothing else's, so the
// build writes no inline script (the page is the one index.html and its
// files).
//
// The dropdown, the dialog layer, the theme, the stylesheet and the words are this app's own
// (`src/components`, `src/theme`, `src/styles`, `src/locales`), and the types the Rust tests write
// (the endpoint rows, the arbiter's snapshot, the AI settings) come from `@sskrc/ai-router-types`, read as source
// from this workspace's apps/ai-types. The row editor and its words are this app's too: it reads no file of the
// web app.
//
// The script that stamps the theme before the first paint is `assets/theme-init.js`, served next to the page
// (`/ui/theme-init.js`, where index.html asks for it): the build writes it into `dist/`, the dev server answers
// for it. It stays a file and not an inline script for the router's policy (`script-src 'self'`).
const themeInitPlugin = (): Plugin => {
  const read = () => fs.readFileSync(new URL('./assets/theme-init.js', import.meta.url))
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
