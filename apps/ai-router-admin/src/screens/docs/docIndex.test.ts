import { describe, expect, it } from 'vitest'
import type { DocPage } from '../../api/types'
import { SCREEN_WORDS_ID, buildToc, defaultPageId, docHash, findPrompt, pageUrl, parseDocHash, promptOf, resolveLink, searchPages } from './docIndex'
import { parseMarkdown } from './markdown'

const doc = (id: string, group: DocPage['group'], markdown = '', extra: Partial<DocPage> = {}): DocPage => ({ id, title: id.toUpperCase(), group, markdown, links: {}, ...extra })

const PAGES: DocPage[] = [
  doc('connect-apps', 'guide'),
  doc('reference', 'router-api', '# Reference\n\n## Chat\n\nPOST /v1/chat/completions takes a model.\n\n## Files\n\nUpload a file.'),
  doc('whisper', 'backend-spec', '# whisper', { service: 'whisper' }),
  doc('openai', 'backend-spec', '# openai\n\n## 実装依頼のプロンプト\n\n説明\n\n```text\nあなたは実装する\n```\n\n## 概要\n\n```text\nnot this\n```', { service: 'openai', links: { 'README.md': 'guide-README', '../backends/anthropic.md': 'anthropic' } }),
  doc('ollama', 'backend-spec', '# ollama', { service: 'ollama' }),
  doc('search', 'backend-spec', '# search', { service: 'search' }),
]

describe('the table of contents', () => {
  it('has the three groups, the screen\'s own page first among the guides, and the specifications by purpose and kind', () => {
    const toc = buildToc(PAGES, 'words')
    expect(toc.map((group) => group.group)).toEqual(['guide', 'router-api', 'backend-spec'])
    expect(toc[0].entries.map((entry) => entry.id)).toEqual([SCREEN_WORDS_ID, 'connect-apps'])
    const specs = toc[2].categories ?? []
    expect(specs.map((category) => [category.category, category.entries.map((entry) => entry.id)])).toEqual([
      ['text', ['ollama', 'openai']],
      ['audio', ['whisper']],
      ['other', ['search']],
    ])
  })

  it('opens on the first guide the router sent', () => {
    expect(defaultPageId(PAGES)).toBe('connect-apps')
    expect(defaultPageId([])).toBe(SCREEN_WORDS_ID)
  })
})

describe('the address', () => {
  it('names a page and a heading after #/docs, and reads back what it writes', () => {
    expect(parseDocHash('#/docs')).toEqual({})
    expect(parseDocHash('#/docs/openai')).toEqual({ page: 'openai' })
    expect(parseDocHash(docHash('openai', '管理画面で行を足す'))).toEqual({ page: 'openai', anchor: '管理画面で行を足す' })
    expect(parseDocHash('#/tokens')).toBeNull()
    expect(parseDocHash('#/docs/%E0%A4%A')).toEqual({ page: '%E0%A4%A' })
    expect(pageUrl({ origin: 'http://h:1', pathname: '/ui/', search: '' }, 'openai')).toBe('http://h:1/ui/#/docs/openai')
  })
})

describe('where a link goes', () => {
  const openai = PAGES[3]
  it('follows the router\'s links table, a heading of the same page, and the outside', () => {
    expect(resolveLink(openai, '../backends/anthropic.md#Some-Heading')).toEqual({ kind: 'doc', page: 'anthropic', anchor: 'some-heading' })
    expect(resolveLink(openai, 'README.md')).toEqual({ kind: 'doc', page: 'guide-README' })
    expect(resolveLink(openai, '#概要')).toEqual({ kind: 'doc', page: 'openai', anchor: '概要' })
    expect(resolveLink(openai, 'https://example.com/x#y')).toEqual({ kind: 'external', href: 'https://example.com/x#y' })
  })

  it('shows as text a file outside the answer and a scheme that is refused', () => {
    expect(resolveLink(openai, '../ai-router.md#x').kind).toBe('dead')
    expect(resolveLink(openai, 'constructor').kind).toBe('dead')
    expect(resolveLink(openai, 'javascript:alert(1)').kind).toBe('dead')
    expect(resolveLink(openai, '//evil.example').kind).toBe('dead')
  })
})

describe('what the copy buttons hand over', () => {
  it('is the first text fence under the prompt heading, and nothing when a page has none', () => {
    expect(promptOf(PAGES[3])).toBe('あなたは実装する')
    expect(promptOf(PAGES[2])).toBeNull()
    expect(findPrompt(parseMarkdown('## 実装依頼のプロンプト\n\n```text\na\n```').blocks)?.index).toBe(1)
    expect(findPrompt(parseMarkdown('## 実装依頼のプロンプト\n\n## 次\n\n```text\nb\n```').blocks)).toBeNull()
  })
})

describe('the search', () => {
  it('needs every word, ranks a title match first, and opens at the heading above the first match', () => {
    const result = searchPages(PAGES, 'file upload')
    expect(result.hits.map((hit) => hit.page.id)).toEqual(['reference'])
    expect(result.hits[0].anchor).toBe('files')
    expect(result.hits[0].excerpt?.match.toLowerCase()).toBe('file')
    expect(searchPages(PAGES, 'WHISPER').hits[0].titleMatch).toBe(true)
    expect(searchPages(PAGES, '   ').hits).toEqual([])
    expect(searchPages(PAGES, 'nothing-here').matches).toBe(0)
  })
})
