import { existsSync, readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { describe, expect, it } from 'vitest'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')

describe('what the screen shares with the kit', () => {
  it('stamps the theme with the kit\'s own script, which the build serves (it has to run before the modules load)', () => {
    // One original: the kit's file (held to the kit's theme table by the kit's test). This app keeps no copy of it, and its Vite
    // config reads the file through the kit's exports table, the way it is resolved here.
    const original = createRequire(import.meta.url).resolve('@rag-system/ui-kit/assets/theme-init.js')
    expect(readFileSync(original, 'utf8')).toContain('document.documentElement.dataset.theme')
    expect(existsSync(new URL('../public/theme-init.js', import.meta.url))).toBe(false)
    expect(read('../vite.config.ts')).toContain("resolve('@rag-system/ui-kit/assets/theme-init.js')")
    const page = read('../index.html')
    expect(page.slice(0, page.indexOf('</head>'))).toMatch(/<script src="\/ui\/theme-init\.js"><\/script>/)
  })

  it('writes no inline script, and keeps its one script a file (the router sends script-src \'self\')', () => {
    const page = read('../index.html')
    expect([...page.matchAll(/<script\b([^>]*)>/g)].every((tag) => /\bsrc="/.test(tag[1]))).toBe(true)
    expect(page).not.toMatch(/<script\b[^>]*>(?!\s*<\/script>)/)
  })
})
