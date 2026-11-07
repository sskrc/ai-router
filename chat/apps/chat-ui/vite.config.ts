import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

// `pnpm build` builds the package on its own, from its own node_modules: a
// file that reaches for something the package does not declare (a library, the
// web app's source) fails here, where the app's build would find it by
// accident. The apps read the package's source through its `exports` (as the
// kit's are read), so the output is a check, and what an app ships is what
// its own build bundles from the same files.
//
// One entry per module of the table (the stylesheets and the fakes for the
// apps' tests are not modules to ship). The libraries and the two packages of
// this repository the chat uses stay outside the output, as dependencies.
const root = fileURLToPath(new URL('.', import.meta.url))
const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as {
  exports: Record<string, string>
  dependencies: Record<string, string>
  peerDependencies: Record<string, string>
}

const entries = Object.fromEntries(
  Object.entries(pkg.exports)
    .filter(([key, target]) => /\.tsx?$/.test(target) && !key.startsWith('./testing/'))
    .map(([key, target]) => [key.replace(/^\.\//, ''), fileURLToPath(new URL(target, new URL('.', import.meta.url)))]),
)

const external = [...Object.keys(pkg.dependencies), ...Object.keys(pkg.peerDependencies)].map((name) => new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&')}(/|$)`))

export default defineConfig({
  root,
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true,
    sourcemap: false,
    lib: { entry: entries, formats: ['es'] },
    rollupOptions: { external },
  },
})
