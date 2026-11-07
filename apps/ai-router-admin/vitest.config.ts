import { defineConfig } from 'vitest/config'

export default defineConfig({
  // The row editor renders a ui-kit dropdown: both ask for one React (vite.config.ts says why).
  resolve: { dedupe: ['react', 'react-dom', 'react-i18next', 'i18next', 'lucide-react'] },
  // The kit's .tsx comes installed from its Release's tarball, where no tsconfig
  // of this app says how its JSX is compiled: the automatic runtime for every
  // file, as the build's @vitejs/plugin-react does (else `React is not defined`).
  esbuild: { jsx: 'automatic' },
  test: {
    // Pure logic only (the policy form, the drafts, the API client), as in the web app.
    environment: 'node',
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    globals: false,
    // vitest 5.0.5 keeps a module cache in the workspace root's node_modules,
    // which the container's Vite user owns (the host cannot write it). The
    // tests are quick pure logic; the cache buys nothing.
    fsModuleCache: false,
  },
})
