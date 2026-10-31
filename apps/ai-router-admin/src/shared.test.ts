import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')

describe('what the screen shares with the web app', () => {
  it('stamps the theme with the web app\'s own script, copied (it has to run before the modules load)', () => {
    expect(read('../public/theme-init.js')).toBe(read('../../frontend-web/public/theme-init.js'))
  })

  it('writes no inline script, and keeps its one script a file (the router sends script-src \'self\')', () => {
    const page = read('../index.html')
    expect([...page.matchAll(/<script\b([^>]*)>/g)].every((tag) => /\bsrc="/.test(tag[1]))).toBe(true)
    expect(page).not.toMatch(/<script\b[^>]*>(?!\s*<\/script>)/)
  })
})
