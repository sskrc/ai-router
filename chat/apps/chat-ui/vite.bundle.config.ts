import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

// One self-contained ES module and one stylesheet, for a page that has no
// bundler (`examples/plain-html` takes the package's `dist/` through one;
// this is for the page that cannot): React, the kit, the types and the
// element's registration are inside `dist/ai-chat.bundle.js`, and the chat's
// and the kit's CSS are in `dist/ai-chat.bundle.css` (the math fonts are in it as
// `data:` URLs, which the page's `font-src` has to allow). They are the package's
// `./bundle` and `./bundle.css`.
//
// It writes beside `pnpm build`'s output (`emptyOutDir: false`), so both can
// be in `dist/`. The chat's dialogs are loaded when first drawn (`import()`);
// they are folded into the file, so the page loads one script.
const root = fileURLToPath(new URL('.', import.meta.url))

export default defineConfig({
  root,
  // The libraries test `process.env.NODE_ENV`; a page has no `process`.
  define: { 'process.env.NODE_ENV': JSON.stringify('production') },
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: false,
    sourcemap: false,
    cssCodeSplit: false,
    lib: {
      entry: fileURLToPath(new URL('./src/bundle.ts', import.meta.url)),
      formats: ['es'],
      fileName: () => 'ai-chat.bundle.js',
      cssFileName: 'ai-chat.bundle',
    },
    rollupOptions: {
      output: { inlineDynamicImports: true },
      // framer-motion starts its files with "use client" for server frameworks; a bundle for the browser has no use for it, and one line of the log for each file hides a real warning.
      onwarn(warning, warn) {
        if (warning.code !== 'MODULE_LEVEL_DIRECTIVE') warn(warning)
      },
    },
  },
})
