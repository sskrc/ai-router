import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { DocPage } from '../../api/types'
import MarkdownView from './MarkdownView'
import { parseInline, parseMarkdown, safeHref, slugOf } from './markdown'

const page = (markdown: string, links: Record<string, string> = {}): DocPage => ({ id: 'p', title: 'p', group: 'guide', markdown, links })
const html = (markdown: string, links?: Record<string, string>) => renderToStaticMarkup(createElement(MarkdownView, { page: page(markdown, links) }))

describe('reading Markdown', () => {
  it('reads headings with the anchors GitHub gives (and numbers a repeat)', () => {
    const { headings } = parseMarkdown('# A `b` c\n\n## 管理画面で行を足す\n\n## Same\n\n## Same\n\n```\n## not a heading\n```')
    expect(headings.map((heading) => heading.slug)).toEqual(['a-b-c', '管理画面で行を足す', 'same', 'same-1'])
    expect(slugOf('Hello, [World](x.md) <b>!</b>')).toBe('hello-world-')
  })

  it('reads tables (an escaped pipe stays in its cell), nested lists with a table and a fence inside an item, and fences', () => {
    const { blocks } = parseMarkdown(['| a | b |', '| --- | :-: |', '| `x \\| y` | 2 |', '', '- one', '  - two', '  ```bash', '  curl x', '  ```', '  | k | v |', '  | - | - |', '  | 1 | 2 |', '- three', '', '```text', '| not | table |', '```'].join('\n'))
    expect(blocks.map((block) => block.t)).toEqual(['table', 'list', 'code'])
    const table = blocks[0]
    expect(table.t === 'table' && table.align).toEqual([null, 'center'])
    const list = blocks[1]
    if (list.t !== 'list') throw new Error('list')
    expect(list.items).toHaveLength(2)
    expect(list.items[0].map((block) => block.t)).toEqual(['paragraph', 'list', 'code', 'table'])
    expect(blocks[2]).toEqual({ t: 'code', lang: 'text', text: '| not | table |' })
  })

  it('reads emphasis and code in a line, and leaves identifiers with underscores alone', () => {
    expect(parseInline('**b** and `a_b_c` and max_parallel_x')).toEqual([
      { t: 'strong', children: [{ t: 'text', text: 'b' }] },
      { t: 'text', text: ' and ' },
      { t: 'code', text: 'a_b_c' },
      { t: 'text', text: ' and max_parallel_x' },
    ])
  })

  it('reads every document of docs/api and docs/backends without leaving table or fence marks in the text', () => {
    const root = new URL('../../../../../docs/', import.meta.url).pathname
    const files = ['api', 'backends'].flatMap((dir) => readdirSync(join(root, dir)).map((name) => join(root, dir, name))).filter((file) => file.endsWith('.md'))
    expect(files.length).toBeGreaterThan(20)
    for (const file of files) {
      const text = renderToStaticMarkup(createElement(MarkdownView, { page: page(readFileSync(file, 'utf8')) }))
      const outsideCode = text.replace(/<pre[\s\S]*?<\/pre>/g, '')
      expect(outsideCode, file).not.toContain('| --- |')
      expect(outsideCode, file).not.toContain('```')
    }
  })
})

describe('what a document cannot do to the page', () => {
  it('shows <script> and event-handler markup as text, never as elements', () => {
    const out = html('<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n<a href="javascript:alert(1)" onclick="x()">hi</a>\n\n| <b onmouseover=x>h</b> |\n| - |\n| <script>x</script> |')
    expect(out).not.toMatch(/<script|<img|<b |<a href="javascript/i)
    expect(out).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
  })

  it('makes no link of a javascript:, data: or vbscript: target, however it is spelled', () => {
    const out = html('[a](javascript:alert(1)) [b](  JaVaScRiPt:alert(1)) [c](java\tscript:alert(1)) [d](data:text/html,x) [e](vbscript:x) [f](<javascript:x>) <javascript:alert(1)>')
    expect(out).not.toMatch(/href="[^"]*(javascript|data|vbscript):/i)
    expect(out).not.toMatch(/<a /)
  })

  it('opens an outside link in a new tab with rel noopener noreferrer, and refuses other schemes', () => {
    const out = html('[x](https://example.com/a?b=1&c=2) and https://example.org/z.')
    expect(out).toContain('href="https://example.com/a?b=1&amp;c=2" target="_blank" rel="noopener noreferrer"')
    expect(out).toContain('href="https://example.org/z"')
    expect(safeHref('mailto:a@b.c')).toBe('mailto:a@b.c')
    expect(safeHref('//evil.example/x')).toBeNull()
    expect(safeHref('file:///etc/passwd')).toBeNull()
  })

  it('makes no HTML string: the markup in a heading, a cell and a code fence is escaped', () => {
    const out = html('## <i onclick=x>t</i>\n\n```html\n<script>x</script>\n```')
    expect(out).not.toMatch(/<i |<script/)
    expect(out).toContain('&lt;script&gt;x&lt;/script&gt;')
  })
})
