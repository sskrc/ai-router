import { useMemo, useState } from 'react'
import { BookOpen, Search } from 'lucide-react'
import type { Lang } from '../session'
import type { DocGroup, DocPage } from '../types'

interface Props {
  lang: Lang
  pages: DocPage[]
}

const GROUP_LABELS: Record<DocGroup, { ja: string; en: string }> = {
  guide: { ja: '運用ガイド', en: 'Guides' },
  'router-api': { ja: 'Router API', en: 'Router API' },
  'backend-spec': { ja: 'エンジン仕様', en: 'Backend Specs' },
}

export const DocsScreen: React.FC<Props> = ({ lang, pages }) => {
  const ja = lang === 'ja'
  const [query, setQuery] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(pages[0]?.id ?? null)

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return pages
    return pages.filter(
      (p) =>
        p.title.toLowerCase().includes(q) ||
        p.id.toLowerCase().includes(q) ||
        p.markdown.toLowerCase().includes(q),
    )
  }, [pages, query])

  const selected = filtered.find((p) => p.id === selectedId) ?? filtered[0] ?? null

  const grouped = useMemo(() => {
    const map = new Map<DocGroup, DocPage[]>()
    for (const g of ['guide', 'router-api', 'backend-spec'] as const) map.set(g, [])
    for (const p of filtered) {
      map.get(p.group)?.push(p)
    }
    return map
  }, [filtered])

  return (
    <div style={{ display: 'grid', gridTemplateColumns: '280px 1fr', gap: 16, alignItems: 'start' }}>
      <div className="card" style={{ display: 'flex', flexDirection: 'column', gap: 12, maxHeight: 'calc(100vh - 140px)', overflowY: 'auto' }}>
        <div style={{ position: 'relative' }}>
          <Search size={14} style={{ position: 'absolute', left: 10, top: '50%', transform: 'translateY(-50%)', color: 'var(--text-faint)' }} />
          <input
            className="input"
            style={{ paddingLeft: 30 }}
            placeholder={ja ? 'ドキュメントを検索…' : 'Search docs…'}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>

        {(['guide', 'router-api', 'backend-spec'] as const).map((g) => {
          const items = grouped.get(g) ?? []
          if (items.length === 0) return null
          return (
            <div key={g} style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <div className="beta-nav-group-label">{ja ? GROUP_LABELS[g].ja : GROUP_LABELS[g].en}</div>
              {items.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={`beta-nav-item ${selected?.id === p.id ? 'is-active' : ''}`}
                  style={{ padding: '6px 10px', fontSize: 12.5 }}
                  onClick={() => setSelectedId(p.id)}
                >
                  <BookOpen size={13} style={{ flexShrink: 0 }} />
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{p.title}</span>
                </button>
              ))}
            </div>
          )
        })}
      </div>

      <div className="card" style={{ minWidth: 0 }}>
        {!selected ? (
          <div style={{ color: 'var(--text-faint)' }}>{ja ? 'ドキュメントがありません。' : 'No documents.'}</div>
        ) : (
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12, paddingBottom: 12, borderBottom: '1px solid var(--border)' }}>
              <span className="pill pill-primary">{ja ? GROUP_LABELS[selected.group].ja : GROUP_LABELS[selected.group].en}</span>
              <h2 style={{ margin: 0, fontSize: 18 }}>{selected.title}</h2>
            </div>
            <pre
              className="mono"
              style={{
                whiteSpace: 'pre-wrap',
                wordBreak: 'break-word',
                fontSize: 13,
                lineHeight: 1.65,
                margin: 0,
                color: 'var(--text)',
              }}
            >
              {selected.markdown}
            </pre>
          </div>
        )}
      </div>
    </div>
  )
}
