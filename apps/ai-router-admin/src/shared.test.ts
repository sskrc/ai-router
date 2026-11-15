import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')

/** Every file under `src/` that is not a test. */
const sources = (dir = fileURLToPath(new URL('.', import.meta.url))): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return sources(path)
    return /\.(ts|tsx|css)$/.test(name) && !/\.test\./.test(name) ? [path] : []
  })

describe('what the page loads before its modules', () => {
  it('stamps the theme with its own script, which the build serves (it has to run before the modules load)', () => {
    // One original: assets/theme-init.js (held to the theme table by theme/themeInit.test.ts). The page asks for
    // /ui/theme-init.js, and the Vite config serves it in dev and emits it into the build; no copy is kept in public/.
    expect(read('../assets/theme-init.js')).toContain('document.documentElement.dataset.theme')
    expect(existsSync(new URL('../public/theme-init.js', import.meta.url))).toBe(false)
    expect(read('../vite.config.ts')).toContain("'./assets/theme-init.js'")
    const page = read('../index.html')
    expect(page.slice(0, page.indexOf('</head>'))).toMatch(/<script src="\/ui\/theme-init\.js"><\/script>/)
  })

  it('writes no inline script, and keeps its one script a file (the router sends script-src \'self\')', () => {
    const page = read('../index.html')
    expect([...page.matchAll(/<script\b([^>]*)>/g)].every((tag) => /\bsrc="/.test(tag[1]))).toBe(true)
    expect(page).not.toMatch(/<script\b[^>]*>(?!\s*<\/script>)/)
  })

  it('reads nothing of the ui-kit package: the screen keeps its own parts', () => {
    for (const path of [...sources(), fileURLToPath(new URL('../vite.config.ts', import.meta.url)), fileURLToPath(new URL('../vitest.config.ts', import.meta.url))]) {
      expect(readFileSync(path, 'utf8'), path).not.toContain('@sskrc/ui-kit')
    }
  })

  it('defines every colour, space and size the stylesheets and the markup name (a missing token paints nothing)', () => {
    const tokens = read('./styles/tokens.css')
    const defined = new Set([...tokens.matchAll(/^\s*(--[\w-]+)\s*:/gm)].map((match) => match[1]))
    const missing = new Set<string>()
    for (const path of sources()) {
      // `var(--x, fallback)` has one; the rest need a row in tokens.css.
      for (const match of readFileSync(path, 'utf8').matchAll(/var\((--[\w-]+)\s*\)/g)) if (!defined.has(match[1])) missing.add(match[1])
    }
    expect([...missing]).toEqual([])
  })
})
