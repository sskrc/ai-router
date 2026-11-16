/**
 * A small Markdown reader for the documents the router embeds (`GET /admin/docs`): headings, paragraphs, lists (nested,
 * with blocks inside an item), tables, fenced code, quotes, rules, and inside a line code, links, bold, italic and
 * strikethrough. It makes a tree, never HTML: the view builds React elements from the tree, so nothing a document
 * says can become markup or a script (`<script>` is the text "<script>"), and a link's target is checked by
 * `safeHref` before it is an `href`. What it does not read (setext headings, indented code, raw HTML, reference links,
 * images) is shown as the text it is.
 */

export type Inline =
  | { t: 'text'; text: string }
  | { t: 'code'; text: string }
  | { t: 'strong' | 'em' | 'del'; children: Inline[] }
  | { t: 'link'; target: string; children: Inline[] }
  | { t: 'br' }

export type Align = 'left' | 'center' | 'right' | null

export type Block =
  | { t: 'heading'; level: number; raw: string; children: Inline[]; slug: string; /** The line of the document it is on (top level only), else -1. */ line: number }
  | { t: 'paragraph'; children: Inline[] }
  | { t: 'code'; lang: string; text: string }
  | { t: 'list'; ordered: boolean; start: number; items: Block[][] }
  | { t: 'table'; head: Inline[][]; align: Align[]; rows: Inline[][][] }
  | { t: 'quote'; children: Block[] }
  | { t: 'hr' }

export interface Heading {
  level: number
  /** The heading as written, without the `#`s. */
  raw: string
  slug: string
  line: number
}

export interface Parsed {
  blocks: Block[]
  /** Every heading, in the order of the document. */
  headings: Heading[]
}

/** The anchor GitHub gives a heading (and `scripts/check-doc-links.py` checks links against): the same steps. */
export const slugOf = (heading: string): string => {
  const text = heading.replace(/<[^>]+>/g, '').replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/`/g, '').trim().toLowerCase()
  return [...text].filter((ch) => ch === ' ' || ch === '-' || ch === '_' || /[\p{L}\p{N}\p{M}]/u.test(ch)).join('').replaceAll(' ', '-')
}

const SCHEME = /^[a-z][a-z0-9+.-]*:/i

/**
 * What an `href` may be made of a link's target: `http:`, `https:` and `mailto:` addresses only. Anything with another
 * scheme (`javascript:`, `data:`, `vbscript:`, ...) is refused, as is an address that has to hide a scheme behind
 * control characters or spaces (`java\tscript:`): those are stripped before the check, as a browser strips them.
 */
export const safeHref = (target: string): string | null => {
  // eslint-disable-next-line no-control-regex
  const cleaned = target.replace(/[\u0000-\u0020\u007f-\u009f\u200b-\u200f\u2028\u2029\ufeff]/g, '')
  if (!SCHEME.test(cleaned)) return null
  return /^(https?|mailto):/i.test(cleaned) && cleaned.length > 0 ? cleaned : null
}

// ---------------------------------------------------------------- inline

const ESCAPABLE = /[!-/:-@[-`{-~]/
const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' }

const isSpace = (ch: string | undefined): boolean => ch === undefined || /\s/.test(ch)
const isWord = (ch: string | undefined): boolean => ch !== undefined && /[\p{L}\p{N}]/u.test(ch)

/** The index just after the code span that opens at `at` (a run of backticks), or -1 when the run is never closed. */
const codeSpanEnd = (src: string, at: number): number => {
  let run = 0
  while (src[at + run] === '`') run++
  let i = at + run
  while (i < src.length) {
    if (src[i] !== '`') {
      i++
      continue
    }
    let n = 0
    while (src[i + n] === '`') n++
    if (n === run) return i + n
    i += n
  }
  return -1
}

/** The index of the `]` that closes the `[` at `at`, skipping code spans, escapes and inner brackets; -1 if none. */
const bracketEnd = (src: string, at: number): number => {
  let depth = 0
  for (let i = at; i < src.length; i++) {
    const ch = src[i]
    if (ch === '\\') i++
    else if (ch === '`') {
      const end = codeSpanEnd(src, i)
      if (end > 0) i = end - 1
    } else if (ch === '[') depth++
    else if (ch === ']' && --depth === 0) return i
  }
  return -1
}

/** `(target "title")` at `at` (the `(`): the target and the index after the `)`, or null when it is not one. */
const destinationAt = (src: string, at: number): { target: string; end: number } | null => {
  let i = at + 1
  while (src[i] === ' ' || src[i] === '\n') i++
  let target = ''
  if (src[i] === '<') {
    const close = src.indexOf('>', i)
    if (close < 0 || src.slice(i, close).includes('\n')) return null
    target = src.slice(i + 1, close)
    i = close + 1
  } else {
    let depth = 0
    const from = i
    while (i < src.length && !/\s/.test(src[i])) {
      if (src[i] === '\\') i++
      else if (src[i] === '(') depth++
      else if (src[i] === ')') {
        if (depth === 0) break
        depth--
      }
      i++
    }
    target = src.slice(from, i).replace(/\\([!-/:-@[-`{-~])/g, '$1')
  }
  while (src[i] === ' ' || src[i] === '\n') i++
  if (src[i] === '"' || src[i] === "'") {
    const close = src.indexOf(src[i], i + 1)
    if (close < 0) return null
    i = close + 1
    while (src[i] === ' ' || src[i] === '\n') i++
  }
  return src[i] === ')' ? { target, end: i + 1 } : null
}

/** The closer of an emphasis that opens at `from` (the first character after its opener): the index of `delim`, or -1. */
const closerOf = (src: string, from: number, delim: string): number => {
  const single = delim.length === 1
  for (let i = from; i < src.length; i++) {
    const ch = src[i]
    if (ch === '\\') i++
    else if (ch === '`') {
      const end = codeSpanEnd(src, i)
      if (end > 0) i = end - 1
    } else if (ch === delim[0]) {
      let run = 0
      while (src[i + run] === delim[0]) run++
      if (single ? run === 1 : run >= delim.length) {
        if (!isSpace(src[i - 1]) && i > from) {
          if (delim[0] !== '_' || !isWord(src[i + delim.length])) return i
        }
      }
      i += run - 1
    }
  }
  return -1
}

const URL_CHARS = /^https?:\/\/[A-Za-z0-9\-._~:/?#[\]@!$&'()*+,;=%]+/

export const parseInline = (src: string, inLink = false): Inline[] => {
  const out: Inline[] = []
  let buffer = ''
  const flush = () => {
    if (buffer) out.push({ t: 'text', text: buffer })
    buffer = ''
  }
  let i = 0
  while (i < src.length) {
    const ch = src[i]
    if (ch === '\\') {
      if (src[i + 1] === '\n') {
        flush()
        out.push({ t: 'br' })
        i += 2
      } else if (i + 1 < src.length && ESCAPABLE.test(src[i + 1])) {
        buffer += src[i + 1]
        i += 2
      } else {
        buffer += ch
        i++
      }
    } else if (ch === '`') {
      const end = codeSpanEnd(src, i)
      if (end < 0) {
        let run = 0
        while (src[i + run] === '`') run++
        buffer += '`'.repeat(run)
        i += run
        continue
      }
      let run = 0
      while (src[i + run] === '`') run++
      let text = src.slice(i + run, end - run).replace(/\n/g, ' ')
      if (text.length > 2 && text.startsWith(' ') && text.endsWith(' ') && text.trim() !== '') text = text.slice(1, -1)
      flush()
      out.push({ t: 'code', text })
      i = end
    } else if (ch === '!' && src[i + 1] === '[') {
      // An image is not loaded: its description stands in for it.
      const close = bracketEnd(src, i + 1)
      const dest = close > 0 && src[close + 1] === '(' ? destinationAt(src, close + 1) : null
      if (dest) {
        flush()
        out.push(...parseInline(src.slice(i + 2, close), inLink))
        i = dest.end
      } else {
        buffer += ch
        i++
      }
    } else if (ch === '[' && !inLink) {
      const close = bracketEnd(src, i)
      const dest = close > 0 && src[close + 1] === '(' ? destinationAt(src, close + 1) : null
      if (dest) {
        flush()
        out.push({ t: 'link', target: dest.target, children: parseInline(src.slice(i + 1, close), true) })
        i = dest.end
      } else {
        buffer += ch
        i++
      }
    } else if (ch === '<' && !inLink) {
      const auto = /^<((?:https?:\/\/|mailto:)[^\s<>]+)>/.exec(src.slice(i))
      if (auto) {
        flush()
        out.push({ t: 'link', target: auto[1], children: [{ t: 'text', text: auto[1] }] })
        i += auto[0].length
      } else {
        buffer += ch
        i++
      }
    } else if (ch === 'h' && !inLink && !isWord(src[i - 1]) && URL_CHARS.test(src.slice(i, i + 2048))) {
      let url = URL_CHARS.exec(src.slice(i, i + 2048))![0]
      // Trailing punctuation belongs to the sentence; a `)` only when no `(` came before in the address.
      for (;;) {
        const last = url[url.length - 1]
        if (/[.,;:!?'*]/.test(last) || (last === ')' && (url.match(/\(/g)?.length ?? 0) < (url.match(/\)/g)?.length ?? 0))) url = url.slice(0, -1)
        else break
      }
      flush()
      out.push({ t: 'link', target: url, children: [{ t: 'text', text: url }] })
      i += url.length
    } else if (ch === '*' || ch === '_' || ch === '~') {
      let run = 0
      while (src[i + run] === ch) run++
      const delim = ch === '~' ? (run >= 2 ? '~~' : '') : run >= 2 ? ch + ch : ch
      const after = src[i + delim.length]
      const before = src[i - 1]
      const opens = delim !== '' && !isSpace(after) && (ch !== '_' || !isWord(before))
      const close = opens ? closerOf(src, i + delim.length, delim) : -1
      if (close > 0) {
        flush()
        const children = parseInline(src.slice(i + delim.length, close), inLink)
        out.push({ t: ch === '~' ? 'del' : delim.length === 2 ? 'strong' : 'em', children })
        i = close + delim.length
      } else {
        buffer += ch.repeat(run)
        i += run
      }
    } else if (ch === '&') {
      const entity = /^&(#\d{1,7}|#x[0-9a-fA-F]{1,6}|[a-z]+);/.exec(src.slice(i, i + 12))
      let decoded: string | undefined
      if (entity) {
        const name = entity[1]
        if (name[0] === '#') {
          const code = name[1] === 'x' ? parseInt(name.slice(2), 16) : parseInt(name.slice(1), 10)
          decoded = code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : undefined
        } else decoded = ENTITIES[name]
      }
      if (entity && decoded !== undefined) {
        buffer += decoded
        i += entity[0].length
      } else {
        buffer += ch
        i++
      }
    } else if (ch === '\n') {
      if (buffer.endsWith('  ')) {
        buffer = buffer.replace(/ +$/, '')
        flush()
        out.push({ t: 'br' })
      } else buffer += '\n'
      i++
    } else {
      buffer += ch
      i++
    }
  }
  flush()
  return out
}

/** The plain text of inline parts (for a search excerpt, a label). */
export const plainText = (inlines: Inline[]): string =>
  inlines.map((part) => (part.t === 'text' || part.t === 'code' ? part.text : part.t === 'br' ? ' ' : plainText(part.children))).join('')

// ---------------------------------------------------------------- blocks

const FENCE = /^( {0,3})(`{3,}|~{3,})\s*([^\s`]*)[^`]*$/
const HEADING = /^ {0,3}(#{1,6})[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$/
const RULE = /^ {0,3}([-*_])(?: *\1){2,} *$/
const QUOTE = /^ {0,3}>/
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])( +|$)/
const SEPARATOR = /^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?\s*$/

const indentOf = (line: string): number => line.length - line.trimStart().length

/** The cells of a table row: split on the pipes that are not escaped, the outer pipes dropped. */
export const splitRow = (line: string): string[] => {
  const cells: string[] = []
  let cell = ''
  const text = line.trim()
  for (let i = 0; i < text.length; i++) {
    if (text[i] === '\\' && text[i + 1] === '|') {
      cell += '|'
      i++
    } else if (text[i] === '|') {
      cells.push(cell)
      cell = ''
    } else cell += text[i]
  }
  cells.push(cell)
  if (text.startsWith('|')) cells.shift()
  if (text.endsWith('|') && !text.endsWith('\\|')) cells.pop()
  return cells.map((one) => one.trim())
}

const hasPipe = (line: string): boolean => /(^|[^\\])\|/.test(line)

const isTableStart = (lines: string[], i: number): boolean =>
  i + 1 < lines.length && hasPipe(lines[i]) && SEPARATOR.test(lines[i + 1]) && lines[i + 1].includes('-') && splitRow(lines[i]).length === splitRow(lines[i + 1]).length

const alignOf = (cell: string): Align => (cell.startsWith(':') && cell.endsWith(':') ? 'center' : cell.endsWith(':') ? 'right' : cell.startsWith(':') ? 'left' : null)

/** A line that begins a block of its own, so a paragraph before it ends. */
const startsBlock = (lines: string[], i: number): boolean => {
  const line = lines[i]
  if (FENCE.test(line) || HEADING.test(line) || RULE.test(line) || QUOTE.test(line) || isTableStart(lines, i)) return true
  const item = ITEM.exec(line)
  return item !== null && item[3] !== '' && (!/\d/.test(item[2]) || /^0*1[.)]$/.test(item[2]))
}

interface Context {
  slugs: Map<string, number>
  headings: Heading[]
}

const parseBlocks = (lines: string[], ctx: Context, top: boolean): Block[] => {
  const blocks: Block[] = []
  let i = 0
  while (i < lines.length) {
    const line = lines[i]
    if (line.trim() === '') {
      i++
      continue
    }
    const fence = FENCE.exec(line)
    if (fence) {
      const marker = fence[2]
      const body: string[] = []
      let j = i + 1
      while (j < lines.length) {
        const close = /^ {0,3}(`{3,}|~{3,})\s*$/.exec(lines[j])
        if (close && close[1][0] === marker[0] && close[1].length >= marker.length) break
        body.push(lines[j].startsWith(fence[1]) ? lines[j].slice(fence[1].length) : lines[j].trimStart())
        j++
      }
      blocks.push({ t: 'code', lang: fence[3], text: body.join('\n') })
      i = j + 1
      continue
    }
    const heading = HEADING.exec(line)
    if (heading) {
      const raw = heading[2]
      const base = slugOf(raw)
      const seen = ctx.slugs.get(base) ?? 0
      ctx.slugs.set(base, seen + 1)
      const slug = seen === 0 ? base : `${base}-${seen}`
      const at = top ? i : -1
      ctx.headings.push({ level: heading[1].length, raw, slug, line: at })
      blocks.push({ t: 'heading', level: heading[1].length, raw, children: parseInline(raw), slug, line: at })
      i++
      continue
    }
    if (RULE.test(line)) {
      blocks.push({ t: 'hr' })
      i++
      continue
    }
    if (QUOTE.test(line)) {
      const inner: string[] = []
      while (i < lines.length && QUOTE.test(lines[i])) inner.push(lines[i++].replace(/^ {0,3}> ?/, ''))
      blocks.push({ t: 'quote', children: parseBlocks(inner, ctx, false) })
      continue
    }
    if (isTableStart(lines, i)) {
      const head = splitRow(lines[i])
      const align = splitRow(lines[i + 1]).map(alignOf)
      const rows: Inline[][][] = []
      i += 2
      while (i < lines.length && lines[i].trim() !== '' && hasPipe(lines[i]) && !FENCE.test(lines[i])) {
        const cells = splitRow(lines[i])
        rows.push(head.map((_, column) => parseInline(cells[column] ?? '')))
        i++
      }
      blocks.push({ t: 'table', head: head.map((cell) => parseInline(cell)), align, rows })
      continue
    }
    const item = ITEM.exec(line)
    if (item) {
      const [list, next] = parseList(lines, i, ctx)
      blocks.push(list)
      i = next
      continue
    }
    const text: string[] = [line.trim()]
    i++
    while (i < lines.length && lines[i].trim() !== '' && !startsBlock(lines, i)) text.push(lines[i++].trim())
    blocks.push({ t: 'paragraph', children: parseInline(text.join('\n')) })
  }
  return blocks
}

const parseList = (lines: string[], start: number, ctx: Context): [Block, number] => {
  const first = ITEM.exec(lines[start])!
  const ordered = /\d/.test(first[2])
  const startNumber = ordered ? parseInt(first[2], 10) : 1
  const items: Block[][] = []
  let i = start
  while (i < lines.length) {
    const marker = ITEM.exec(lines[i])
    if (!marker || /\d/.test(marker[2]) !== ordered) break
    const spaces = marker[3].length
    const contentAt = marker[1].length + marker[2].length + (spaces === 0 || spaces > 4 ? 1 : spaces)
    const body: string[] = [lines[i].slice(marker[0].length)]
    let j = i + 1
    while (j < lines.length) {
      const next = lines[j]
      if (next.trim() === '') {
        let k = j + 1
        while (k < lines.length && lines[k].trim() === '') k++
        if (k < lines.length && indentOf(lines[k]) >= contentAt) {
          for (; j < k; j++) body.push('')
          continue
        }
        break
      }
      if (indentOf(next) >= contentAt) {
        body.push(next.slice(contentAt))
        j++
        continue
      }
      const last = body[body.length - 1]
      if (ITEM.test(next) || last === '' || startsBlock(lines, j)) break
      // A line of the same paragraph that is not indented ("lazy continuation").
      body.push(next.trim())
      j++
    }
    items.push(parseBlocks(body, ctx, false))
    i = j
    // A blank line between two items does not end the list (a loose list).
    let k = i
    while (k < lines.length && lines[k].trim() === '') k++
    const sibling = k < lines.length ? ITEM.exec(lines[k]) : null
    if (sibling && /\d/.test(sibling[2]) === ordered && indentOf(lines[k]) < contentAt) i = k
  }
  return [{ t: 'list', ordered, start: startNumber, items }, i]
}

export const parseMarkdown = (markdown: string): Parsed => {
  const ctx: Context = { slugs: new Map(), headings: [] }
  const blocks = parseBlocks(markdown.replace(/\r\n?/g, '\n').split('\n'), ctx, true)
  return { blocks, headings: ctx.headings }
}

const cache = new WeakMap<object, Parsed>()

/** The parse of a page, made once: the view, the search and the prompt all read the same tree. */
export const parsedPage = (page: { markdown: string }): Parsed => {
  let parsed = cache.get(page)
  if (!parsed) {
    parsed = parseMarkdown(page.markdown)
    cache.set(page, parsed)
  }
  return parsed
}
