import { CATEGORY_IDS, KINDS, OTHER_CATEGORY, categoryOf } from '../../kinds/catalog'
import type { CategoryKey } from '../../kinds/catalog'
import { DOC_GROUPS } from '../../api/types'
import type { DocGroup, DocPage } from '../../api/types'
import { parsedPage, safeHref } from './markdown'
import type { Block } from './markdown'

/**
 * The pure logic of the docs screen: the table of contents, the search, where a link goes, the address of a page, and
 * the text the copy buttons hand over. Nothing here touches the page, so the tests run it as it is.
 */

/** The page the screen makes itself (the table of what it calls things), listed with the guides. Not a page of the router's answer. */
export const SCREEN_WORDS_ID = 'screen-words'

// ---------------------------------------------------------------- the table of contents

export interface TocEntry {
  id: string
  title: string
  /** The kind of backend the page is about (`backend-spec`): its icon is that kind's. */
  service?: string
  /** The page of this screen's own words, not a document of the router. */
  builtin?: boolean
}

export interface TocGroup {
  group: DocGroup
  /** The pages of the group, in the router's order (not for `backend-spec`: see `categories`). */
  entries: TocEntry[]
  /** `backend-spec` only: the pages under the purpose of their kind, in the order of `src/kinds/`. */
  categories?: { category: CategoryKey; entries: TocEntry[] }[]
}

const KIND_ORDER: readonly string[] = KINDS.map((kind) => kind.service)
const CATEGORY_ORDER: readonly CategoryKey[] = [...CATEGORY_IDS, OTHER_CATEGORY]

/**
 * The three groups, in the order the router lists them. The guides start with this screen's own page. The pages of the
 * backends' specifications are filed under the purpose of their kind (text, search vectors, ... as the models screen does)
 * and, inside a purpose, in the order of the kinds table; a page whose kind the table does not know goes under "other".
 */
export const buildToc = (pages: readonly DocPage[], screenWordsTitle: string): TocGroup[] =>
  DOC_GROUPS.map((group): TocGroup => {
    const mine = pages.filter((page) => page.group === group)
    const entries = mine.map((page): TocEntry => ({ id: page.id, title: page.title, ...(page.service === undefined ? {} : { service: page.service }) }))
    if (group === 'guide') return { group, entries: [{ id: SCREEN_WORDS_ID, title: screenWordsTitle, builtin: true }, ...entries] }
    if (group !== 'backend-spec') return { group, entries }
    const rank = (entry: TocEntry) => {
      const at = entry.service === undefined ? -1 : KIND_ORDER.indexOf(entry.service)
      return at < 0 ? KIND_ORDER.length : at
    }
    const sorted = entries.map((entry, order) => ({ entry, order })).sort((a, b) => rank(a.entry) - rank(b.entry) || a.order - b.order).map((one) => one.entry)
    const categories = CATEGORY_ORDER.map((category) => ({
      category,
      entries: sorted.filter((entry) => (entry.service === undefined ? OTHER_CATEGORY : categoryOf(entry.service)) === category),
    })).filter((one) => one.entries.length > 0)
    return { group, entries: sorted, categories }
  })

/** A page by its id. */
export const pageById = (pages: readonly DocPage[], id: string | undefined): DocPage | undefined => (id === undefined ? undefined : pages.find((page) => page.id === id))

/** The page of a kind of backend (`service`), for the links to a kind's specification. */
export const pageOfService = (pages: readonly DocPage[], service: string): DocPage | undefined => pages.find((page) => page.group === 'backend-spec' && page.service === service)

/** Where the screen opens when the address names no page: the first of the guides the router sent, else the screen's own page. */
export const defaultPageId = (pages: readonly DocPage[]): string => pages.find((page) => page.group === 'guide')?.id ?? SCREEN_WORDS_ID

// ---------------------------------------------------------------- the address

/** The place the address names inside the docs screen: `#/docs`, `#/docs/<page>`, `#/docs/<page>/<heading>`. */
export interface DocLocation {
  page?: string
  anchor?: string
}

const decode = (part: string): string => {
  try {
    return decodeURIComponent(part)
  } catch {
    return part
  }
}

/** The place in an address, or null when the address is not the docs screen's. */
export const parseDocHash = (hash: string): DocLocation | null => {
  if (hash === '#/docs') return {}
  if (!hash.startsWith('#/docs/')) return null
  const [page, anchor] = hash.slice('#/docs/'.length).split('/', 2)
  return { ...(page ? { page: decode(page) } : {}), ...(anchor ? { anchor: decode(anchor) } : {}) }
}

/** The address of a page (and a heading of it). */
export const docHash = (page: string, anchor?: string): string => `#/docs/${encodeURIComponent(page)}${anchor ? `/${encodeURIComponent(anchor)}` : ''}`

/** The whole address of a place, for the "copy this page's URL" button. */
export const pageUrl = (where: { origin: string; pathname: string; search: string }, page: string, anchor?: string): string =>
  `${where.origin}${where.pathname}${where.search}${docHash(page, anchor)}`

// ---------------------------------------------------------------- links

export type LinkTarget =
  | { kind: 'doc'; page: string; anchor?: string }
  | { kind: 'external'; href: string }
  /** A target the screen cannot open (a file outside the answer, a refused scheme): shown as text. */
  | { kind: 'dead'; target: string }

/**
 * Where a link written in `page` goes, by the rule the router documents for `links`: the part before the first `#` is
 * looked up in the page's `links`; empty means a heading of this page; an `http(s)` address is outside; anything else is
 * shown as text.
 */
export const resolveLink = (page: Pick<DocPage, 'id' | 'links'>, target: string): LinkTarget => {
  const trimmed = target.trim()
  if (trimmed.startsWith('#')) return { kind: 'doc', page: page.id, ...(trimmed.length > 1 ? { anchor: decode(trimmed.slice(1)).toLowerCase() } : {}) }
  // eslint-disable-next-line no-control-regex
  if (/^[a-z][a-z0-9+.-]*:/i.test(trimmed.replace(/[\u0000-\u0020\u007f-\u009f]/g, '')) || trimmed.startsWith('//')) {
    const href = safeHref(trimmed)
    return href === null ? { kind: 'dead', target } : { kind: 'external', href }
  }
  const hashAt = trimmed.indexOf('#')
  const path = hashAt < 0 ? trimmed : trimmed.slice(0, hashAt)
  const fragment = hashAt < 0 ? '' : trimmed.slice(hashAt + 1)
  const has = (key: string) => Object.prototype.hasOwnProperty.call(page.links, key)
  const key = has(path) ? path : path.replace(/^\.\//, '')
  if (!has(key)) return { kind: 'dead', target }
  const id = page.links[key]
  return { kind: 'doc', page: id, ...(fragment ? { anchor: decode(fragment).toLowerCase() } : {}) }
}

// ---------------------------------------------------------------- what the copy buttons hand over

const PROMPT_HEADING = /実装依頼のプロンプト|implementation prompt/i

/**
 * The prompt a backend page opens with: the first ```` ```text ```` fence under the heading "実装依頼のプロンプト", before
 * the next heading of the same or a higher level. `index` is that block's place in the page's blocks, so the view can mark it.
 */
export const findPrompt = (blocks: readonly Block[]): { text: string; index: number } | null => {
  let level = 0
  for (let index = 0; index < blocks.length; index++) {
    const block = blocks[index]
    if (block.t === 'heading') {
      if (level === 0 && PROMPT_HEADING.test(block.raw)) level = block.level
      else if (level > 0 && block.level <= level) return null
    } else if (level > 0 && block.t === 'code' && block.lang.toLowerCase() === 'text') return { text: block.text, index }
  }
  return null
}

/** The prompt of a page, or null when the page has none. */
export const promptOf = (page: DocPage): string | null => findPrompt(parsedPage(page).blocks)?.text ?? null

// ---------------------------------------------------------------- search

export interface Excerpt {
  before: string
  match: string
  after: string
}

export interface SearchHit {
  page: DocPage
  titleMatch: boolean
  /** How many times the words occur in the page (title and text). */
  count: number
  /** The first place a word is found in the text, with what is around it; none when only the title matched. */
  excerpt: Excerpt | null
  /** The heading above that place: the search result opens there. */
  anchor?: string
}

export interface SearchResult {
  hits: SearchHit[]
  /** The occurrences over all pages. */
  matches: number
}

const lowered = new WeakMap<DocPage, { title: string; text: string; sameLength: boolean }>()

const loweredPage = (page: DocPage) => {
  let value = lowered.get(page)
  if (!value) {
    const text = page.markdown.toLowerCase()
    value = { title: page.title.toLowerCase(), text, sameLength: text.length === page.markdown.length }
    lowered.set(page, value)
  }
  return value
}

const occurrences = (haystack: string, word: string): number => {
  let n = 0
  for (let at = haystack.indexOf(word); at >= 0; at = haystack.indexOf(word, at + word.length)) n++
  return n
}

const CONTEXT = 48

/** The words of a query: split on blanks (the wide blank too), lower-cased; the page must have every one. */
export const wordsOf = (query: string): string[] => query.toLowerCase().split(/\s+/).filter((word) => word !== '')

export const excerptAt = (text: string, at: number, length: number): Excerpt => {
  const flat = (part: string) => part.replace(/\s+/g, ' ')
  const from = Math.max(0, at - CONTEXT)
  const to = Math.min(text.length, at + length + CONTEXT)
  return { before: (from > 0 ? '…' : '') + flat(text.slice(from, at)).trimStart(), match: flat(text.slice(at, at + length)), after: flat(text.slice(at + length, to)).trimEnd() + (to < text.length ? '…' : '') }
}

/** The pages that have every word of `query`, the title matches first and then the most mentions. */
export const searchPages = (pages: readonly DocPage[], query: string): SearchResult => {
  const words = wordsOf(query)
  if (words.length === 0) return { hits: [], matches: 0 }
  const hits: (SearchHit & { order: number })[] = []
  pages.forEach((page, order) => {
    const low = loweredPage(page)
    if (!words.every((word) => low.title.includes(word) || low.text.includes(word))) return
    const count = words.reduce((sum, word) => sum + occurrences(low.title, word) + occurrences(low.text, word), 0)
    const titleMatch = words.some((word) => low.title.includes(word))
    let at = -1
    let length = 0
    for (const word of words) {
      const found = low.text.indexOf(word)
      if (found >= 0 && (at < 0 || found < at)) {
        at = found
        length = word.length
      }
    }
    let anchor: string | undefined
    let excerpt: Excerpt | null = null
    if (at >= 0) {
      excerpt = excerptAt(low.sameLength ? page.markdown : low.text, at, length)
      const line = (low.text.slice(0, at).match(/\n/g)?.length ?? 0)
      const above = parsedPage(page).headings.filter((heading) => heading.line >= 0 && heading.line <= line).pop()
      anchor = above?.slug
    }
    hits.push({ page, titleMatch, count, excerpt, ...(anchor === undefined ? {} : { anchor }), order })
  })
  hits.sort((a, b) => Number(b.titleMatch) - Number(a.titleMatch) || b.count - a.count || a.order - b.order)
  return { hits: hits.map((hit) => ({ page: hit.page, titleMatch: hit.titleMatch, count: hit.count, excerpt: hit.excerpt, ...(hit.anchor === undefined ? {} : { anchor: hit.anchor }) })), matches: hits.reduce((sum, hit) => sum + hit.count, 0) }
}

// ---------------------------------------------------------------- shared by the view and the links

/** The address of the page of a kind of backend: a page's id is its file's stem and a kind's page is `docs/backends/<service>.md`, so it is known without the docs loaded. */
export const docHref = (service: string): string => docHash(service)

/** The id of a heading in the page: the anchor the address names (`#/docs/<page>/<anchor>`) is looked up as `doc-h-<anchor>`. */
export const headingElementId = (slug: string): string => `doc-h-${slug}`
