import { defineConfig } from 'vitest/config'

export default defineConfig({
  resolve: { alias: { '@rag-web': new URL('../frontend-web/src', import.meta.url).pathname } },
  test: {
    // Pure logic only (the policy form, the drafts, the API client), as in the web app.
    environment: 'node',
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    globals: false,
  },
})
