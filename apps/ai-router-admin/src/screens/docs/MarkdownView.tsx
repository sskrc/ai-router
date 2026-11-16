import { Fragment } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'lucide-react'
import type { DocPage } from '../../api/types'
import CopyButton from './CopyButton'
import { docHash, findPrompt, headingElementId, resolveLink } from './docIndex'
import { parsedPage } from './markdown'
import type { Block, Inline } from './markdown'
import styles from './MarkdownView.module.css'

interface Ctx {
  page: DocPage
  /** The place of the prompt block among the page's blocks, when the page has one. */
  promptIndex: number | null
  /** The page's first heading when it is the title (`# ...`): the screen shows the title above the page, so it is not drawn again. */
  titleIndex: number
}

const Inlines: React.FC<{ parts: Inline[]; ctx: Ctx }> = ({ parts, ctx }) => (
  <>
    {parts.map((part, i) => {
      switch (part.t) {
        case 'text':
          return <Fragment key={i}>{part.text}</Fragment>
        case 'code':
          return <code key={i} className={styles.inlineCode}>{part.text}</code>
        case 'br':
          return <br key={i} />
        case 'strong':
          return <strong key={i}><Inlines parts={part.children} ctx={ctx} /></strong>
        case 'em':
          return <em key={i}><Inlines parts={part.children} ctx={ctx} /></em>
        case 'del':
          return <del key={i}><Inlines parts={part.children} ctx={ctx} /></del>
        case 'link': {
          const target = resolveLink(ctx.page, part.target)
          const children = <Inlines parts={part.children} ctx={ctx} />
          if (target.kind === 'external') return <a key={i} href={target.href} target="_blank" rel="noopener noreferrer" className={styles.link}>{children}</a>
          // Another page or a heading of this one: opened inside the screen, by the address.
          if (target.kind === 'doc') return <a key={i} href={docHash(target.page, target.anchor)} className={styles.link}>{children}</a>
          return <span key={i} className={styles.dead} title={part.target}>{children}</span>
        }
      }
    })}
  </>
)

const headingTag = (level: number): 'h3' | 'h4' | 'h5' | 'h6' => (['h3', 'h4', 'h5', 'h6'] as const)[Math.min(level, 4) - 1]

const Blocks: React.FC<{ blocks: Block[]; ctx: Ctx; top?: boolean }> = ({ blocks, ctx, top = false }) => {
  const { t } = useTranslation()
  return (
    <>
      {blocks.map((block, i) => {
        switch (block.t) {
          case 'heading': {
            if (top && ctx.titleIndex === i) return null
            const Tag = headingTag(block.level)
            return (
              <Tag key={i} id={headingElementId(block.slug)} className={`${styles.heading} ${styles[`level${Math.min(block.level, 4)}`]}`}>
                <Inlines parts={block.children} ctx={ctx} />
                {block.slug !== '' && (
                  <a href={docHash(ctx.page.id, block.slug)} className={styles.anchor} aria-label={t('admin.docs.anchor', { heading: block.raw })}>
                    <Link size={14} aria-hidden="true" />
                  </a>
                )}
              </Tag>
            )
          }
          case 'paragraph':
            return <p key={i} className={styles.paragraph}><Inlines parts={block.children} ctx={ctx} /></p>
          case 'code': {
            const isPrompt = top && ctx.promptIndex === i
            return (
              <div key={i} className={`${styles.codeBlock} ${isPrompt ? styles.prompt : ''}`}>
                <div className={styles.codeBar}>
                  <span className={styles.lang}>{isPrompt ? t('admin.docs.copy.promptLabel') : block.lang || 'text'}</span>
                  <CopyButton text={block.text} label={isPrompt ? t('admin.docs.copy.prompt') : t('admin.docs.copy.code')} variant={isPrompt ? 'primary' : 'compact'} />
                </div>
                <pre className={styles.pre} tabIndex={0}><code>{block.text}</code></pre>
              </div>
            )
          }
          case 'list': {
            const Tag = block.ordered ? 'ol' : 'ul'
            return (
              <Tag key={i} className={styles.list} {...(block.ordered && block.start !== 1 ? { start: block.start } : {})}>
                {block.items.map((item, n) => <li key={n}><Blocks blocks={item} ctx={ctx} /></li>)}
              </Tag>
            )
          }
          case 'table':
            return (
              <div key={i} className={styles.tableScroll} tabIndex={0} role="region" aria-label={t('admin.docs.table')}>
                <table className={styles.table}>
                  <thead>
                    <tr>{block.head.map((cell, n) => <th key={n} scope="col" data-align={block.align[n] ?? undefined}><Inlines parts={cell} ctx={ctx} /></th>)}</tr>
                  </thead>
                  <tbody>
                    {block.rows.map((row, r) => (
                      <tr key={r}>{row.map((cell, n) => <td key={n} data-align={block.align[n] ?? undefined}><Inlines parts={cell} ctx={ctx} /></td>)}</tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )
          case 'quote':
            return <blockquote key={i} className={styles.quote}><Blocks blocks={block.children} ctx={ctx} /></blockquote>
          case 'hr':
            return <hr key={i} className={styles.rule} />
        }
      })}
    </>
  )
}

/** A page's Markdown, drawn as React elements (no HTML string is made or inserted). */
const MarkdownView: React.FC<{ page: DocPage }> = ({ page }) => {
  const { blocks } = parsedPage(page)
  const prompt = page.group === 'backend-spec' ? findPrompt(blocks) : null
  const first = blocks.findIndex((block) => block.t === 'heading')
  const titleIndex = first >= 0 && blocks[first].t === 'heading' && blocks[first].level === 1 ? first : -1
  return (
    <div className={styles.body}>
      <Blocks blocks={blocks} ctx={{ page, promptIndex: prompt?.index ?? null, titleIndex }} top />
    </div>
  )
}

export default MarkdownView
