// The smallest build of the example: the page, the way a page with a bundler
// would take the built package (`../../dist`, which `pnpm build` writes).
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

export default defineConfig({
  root: fileURLToPath(new URL('.', import.meta.url)),
  // Relative URLs, so the output works from any directory it is served in.
  base: './',
  build: { target: 'es2022', emptyOutDir: true },
});
