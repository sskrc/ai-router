import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import { useTranslation } from 'react-i18next'
import { BookOpen, Braces, Compass, FileText, Languages, RefreshCw, Search, ServerCog, Plus, X } from 'lucide-react'
import ErrorNote from '../../components/ErrorNote'
import { useSession } from '../../SessionContext'
import { CATEGORY_ICONS, kindInfo } from '../../kinds/catalog'
import { KindMark } from '../../kinds/KindMark'
import { addKindHref } from '../../hashTab'
import type { DocGroup, DocPage } from '../../api/types'
import CopyButton from './CopyButton'
import { SCREEN_WORDS_ID, buildToc, defaultPageId, docHash, headingElementId, pageById, pageUrl, parseDocHash, promptOf, searchPages } from './docIndex'
import type { DocLocation, TocEntry } from './docIndex'
import { GLOSSARY } from './glossary'
import MarkdownView from './MarkdownView'
import { parsedPage } from './markdown'
import { useDocs } from './useDocs'
import styles from './DocsScreen.module.css'

const GROUP_ICONS: Record<DocGroup, typeof Compass> = { guide: Compass, 'router-api': Braces, 'backend-spec': ServerCog }
const NO_PAGES: DocPage[] = []

const subscribe = (onChange: () => void): (() => void) => {
  window.addEventListener('hashchange', onChange)
  return () => window.removeEventListener('hashchange', onChange)
}

/** The place the address names in this screen. */
const useDocLocation = (): DocLocation => {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash, () => '')
  return useMemo(() => parseDocHash(hash) ?? {}, [hash])
}

/** The table of what this screen calls things against the names of the API (the screen's own page). */
const ScreenWords: React.FC = () => {
  const { t } = useTranslation()
  return (
    <>
      <p className={styles.pageLead}>{t('admin.docs.page.screenWords.lead')}</p>
      <div className={styles.scroll} tabIndex={0} role="region" aria-label={t('admin.docs.table')}>
        <table className={styles.table}>
          <thead>
            <tr>
              <th scope="col">{t('admin.docs.glossary.screen')}</th>
              <th scope="col">{t('admin.docs.glossary.api')}</th>
              <th scope="col">{t('admin.docs.glossary.meaning')}</th>
            </tr>
          </thead>
          <tbody>
            {GLOSSARY.map((id) => (
              <tr key={id}>
                <th scope="row">{t(`admin.docs.glossary.rows.${id}.screen`)}</th>
                <td><code>{t(`admin.docs.glossary.rows.${id}.api`)}</code></td>
                <td>{t(`admin.docs.glossary.rows.${id}.meaning`)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className={styles.pageLead}>
        <a href={docHash('glossary')} className={styles.inlineLink}>{t('admin.docs.screenWordsMore')}</a>
      </p>
    </>
  )
}

const EntryIcon: React.FC<{ entry: TocEntry }> = ({ entry }) => {
  if (entry.builtin) return <Languages size={16} aria-hidden="true" />
  if (entry.service !== undefined && kindInfo(entry.service)) return <KindMark service={entry.service} size={16} />
  return <FileText size={16} aria-hidden="true" />
}

const sameHash = (a: string, b: string): boolean => {
  try {
    return a === b || decodeURI(a) === decodeURI(b)
  } catch {
    return false
  }
}

/** Scrolls to the heading the address names, else (when a page was just opened) to the top of the page. */
const scrollToPlace = (anchor: string | undefined, top: HTMLElement | null) => {
  const target = anchor ? document.getElementById(headingElementId(anchor)) : null
  ;(target ?? top)?.scrollIntoView({ block: 'start' })
}

const DocsScreen: React.FC = () => {
  const { t } = useTranslation()
  const { api } = useSession()
  const { state, reload } = useDocs(api)
  const where = useDocLocation()
  const [query, setQuery] = useState('')
  const titleRef = useRef<HTMLHeadingElement>(null)
  const shownPage = useRef<string | undefined>(undefined)

  const ready = state.status === 'ready'
  const pages = state.status === 'ready' ? state.answer.pages : NO_PAGES
  const wantedId = where.page ?? (ready ? defaultPageId(pages) : SCREEN_WORDS_ID)
  const builtin = wantedId === SCREEN_WORDS_ID
  const page = builtin ? undefined : pageById(pages, wantedId)
  const toc = useMemo(() => buildToc(pages, t('admin.docs.page.screenWords.title')), [pages, t])
  const search = useMemo(() => (query.trim() === '' ? null : searchPages(pages, query)), [pages, query])
  const prompt = useMemo(() => (page?.group === 'backend-spec' ? promptOf(page) : null), [page])
  const headings = useMemo(() => (page ? parsedPage(page).headings.filter((heading) => heading.level >= 2 && heading.level <= 3 && heading.slug !== '') : []), [page])

  // A page opened from the address or the list starts at its top; an address with a heading scrolls to it.
  const settled = builtin || page !== undefined
  useEffect(() => {
    if (!settled) return
    if (where.anchor || (shownPage.current !== undefined && shownPage.current !== wantedId)) scrollToPlace(where.anchor, titleRef.current)
    shownPage.current = wantedId
  }, [settled, wantedId, where.anchor])

  // The address of the place the screen is already at does not change, so the browser does not scroll: do it for it.
  const onArticleClick = useCallback((event: React.MouseEvent) => {
    const link = (event.target as HTMLElement).closest('a[href^="#/docs/"]')
    if (!link || event.defaultPrevented || event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return
    if (!sameHash(link.getAttribute('href') ?? '', window.location.hash)) return
    event.preventDefault()
    scrollToPlace(parseDocHash(window.location.hash)?.anchor, titleRef.current)
  }, [])

  const entryLink = (entry: TocEntry) => (
    <li key={entry.id}>
      <a href={docHash(entry.id)} className={`${styles.entry} ${wantedId === entry.id ? styles.entryActive : ''}`} aria-current={wantedId === entry.id ? 'page' : undefined}>
        <EntryIcon entry={entry} />
        <span>{entry.title}</span>
      </a>
    </li>
  )

  const title = builtin ? t('admin.docs.page.screenWords.title') : page?.title

  return (
    <section className={styles.screen} aria-labelledby="docs-title">
      <header className={styles.header}>
        <div>
          <h2 id="docs-title" className={styles.title}><BookOpen size={24} aria-hidden="true" /> {t('admin.docs.title')}</h2>
          <p className={styles.lead}>{t('admin.docs.lead')}</p>
        </div>
        <button type="button" className="ui-secondary-action" onClick={reload} disabled={state.status === 'loading'}>
          <RefreshCw size={14} aria-hidden="true" /> {t('admin.docs.reload')}
        </button>
      </header>
      <div className={styles.layout}>
        <aside className={styles.side}>
          <div className={styles.searchBox}>
            <Search size={16} aria-hidden="true" className={styles.searchIcon} />
            <input
              id="docs-search"
              type="search"
              className={`ui-input ${styles.search}`}
              value={query}
              placeholder={t('admin.docs.search.placeholder')}
              aria-label={t('admin.docs.search.label')}
              autoComplete="off"
              spellCheck={false}
              disabled={!ready}
              onChange={(event) => setQuery(event.target.value)}
            />
            {query !== '' && (
              <button type="button" className={`ui-icon-button ${styles.clear}`} aria-label={t('admin.docs.search.clear')} onClick={() => setQuery('')}>
                <X size={14} aria-hidden="true" />
              </button>
            )}
          </div>
          {search ? (
            <div className={styles.results}>
              <p className={styles.summary} role="status">
                {search.hits.length === 0 ? t('admin.docs.search.none', { query: query.trim() }) : t('admin.docs.search.summary', { pages: search.hits.length, matches: search.matches })}
              </p>
              <ul className={styles.hits}>
                {search.hits.map((hit) => (
                  <li key={hit.page.id}>
                    <a href={docHash(hit.page.id, hit.anchor)} className={styles.hit}>
                      <span className={styles.hitTitle}>
                        <EntryIcon entry={{ id: hit.page.id, title: hit.page.title, service: hit.page.service }} />
                        <span>{hit.page.title}</span>
                        <span className={styles.count}>{t('admin.docs.search.count', { count: hit.count })}</span>
                      </span>
                      {hit.excerpt && (
                        <span className={styles.excerpt}>
                          {hit.excerpt.before}<mark>{hit.excerpt.match}</mark>{hit.excerpt.after}
                        </span>
                      )}
                    </a>
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            <nav className={styles.toc} aria-label={t('admin.docs.pages')}>
              {toc.filter((group) => group.entries.length > 0).map((group) => {
                const Icon = GROUP_ICONS[group.group]
                return (
                  <section key={group.group} aria-labelledby={`docs-group-${group.group}`} className={styles.group}>
                    <h3 id={`docs-group-${group.group}`} className={styles.groupTitle}><Icon size={14} aria-hidden="true" /> {t(`admin.docs.groups.${group.group}`)}</h3>
                    {group.categories ? (
                      group.categories.map((category) => {
                        const CategoryIcon = CATEGORY_ICONS[category.category]
                        return (
                          <div key={category.category} className={styles.category}>
                            <h4 className={styles.categoryTitle}><CategoryIcon size={12} aria-hidden="true" /> {t(`admin.kinds.categories.${category.category}.label`)}</h4>
                            <ul className={styles.entries}>{category.entries.map(entryLink)}</ul>
                          </div>
                        )
                      })
                    ) : (
                      <ul className={styles.entries}>{group.entries.map(entryLink)}</ul>
                    )}
                  </section>
                )
              })}
              {state.status === 'loading' && <p className="ui-loading-note">{t('admin.docs.loading')}</p>}
            </nav>
          )}
        </aside>
        <article className={`panel ${styles.page}`} aria-labelledby="docs-page-title" onClick={onArticleClick}>
          {state.status === 'failed' && !builtin ? (
            <div className={styles.failure}>
              <ErrorNote error={state.error} />
              <button type="button" className="ui-secondary-action" onClick={reload}><RefreshCw size={14} aria-hidden="true" /> {t('admin.docs.retry')}</button>
            </div>
          ) : state.status === 'loading' && !builtin ? (
            <p className="ui-loading-note" role="status">{t('admin.docs.loading')}</p>
          ) : !builtin && !page ? (
            <div className={styles.missing}>
              <h3 id="docs-page-title" ref={titleRef} className={styles.pageTitle}>{t('admin.docs.notFound.title')}</h3>
              <p>{t('admin.docs.notFound.body', { page: wantedId })}</p>
              <a href={docHash(defaultPageId(pages))} className={styles.inlineLink}>{t('admin.docs.notFound.back')}</a>
            </div>
          ) : (
            <>
              <header className={styles.pageHead}>
                <h3 id="docs-page-title" ref={titleRef} className={styles.pageTitle}>{title}</h3>
                <div className={styles.tools}>
                  {prompt !== null && <CopyButton text={prompt} label={t('admin.docs.copy.prompt')} variant="primary" />}
                  {page && <CopyButton text={page.markdown} label={t('admin.docs.copy.page')} />}
                  <CopyButton text={() => pageUrl(window.location, wantedId)} label={t('admin.docs.copy.url')} />
                  {page?.group === 'backend-spec' && page.service !== undefined && kindInfo(page.service) && (
                    <a href={addKindHref(page.service)} className={`ui-secondary-action ${styles.addKind}`}><Plus size={14} aria-hidden="true" /> {t('admin.docs.addKind')}</a>
                  )}
                </div>
                {page && <p className={styles.agentHint}>{t('admin.docs.copy.agentHint')}</p>}
              </header>
              {builtin && <ScreenWords />}
              {page && headings.length > 2 && (
                <details className={styles.outline}>
                  <summary>{t('admin.docs.headings')}</summary>
                  <ul>
                    {headings.map((heading) => (
                      <li key={heading.slug} className={heading.level === 3 ? styles.outlineSub : undefined}>
                        <a href={docHash(page.id, heading.slug)}>{heading.raw.replace(/`/g, '')}</a>
                      </li>
                    ))}
                  </ul>
                </details>
              )}
              {page && <MarkdownView key={page.id} page={page} />}
            </>
          )}
        </article>
      </div>
    </section>
  )
}

export default DocsScreen
