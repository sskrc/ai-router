import { defineConfig } from 'vitest/config'

export default defineConfig({
  test: {
    environment: 'node',
    include: ['src/**/*.test.ts'],
    globals: false,
    // The workspace root's node_modules belongs to the container's Vite user;
    // the host cannot write a module cache there (see apps/chat-ui).
    fsModuleCache: false,
  },
})
