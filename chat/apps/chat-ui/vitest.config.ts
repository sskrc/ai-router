import { defineConfig } from 'vitest/config'

// Node environment only, like the web app's and the kit's: the suite covers
// pure logic and server-rendered markup (the stream's events, the thread's
// state, the cards).
export default defineConfig({
  test: {
    environment: 'node',
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    globals: false,
    // vitest keeps a module cache in the workspace root's node_modules, which
    // the container's Vite user owns (the host cannot write it). The suite is
    // quick; the cache buys nothing.
    fsModuleCache: false,
  },
})
