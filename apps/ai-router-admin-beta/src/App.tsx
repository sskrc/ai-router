import { useCallback, useEffect, useMemo, useState } from 'react'
import {
  BookOpen,
  ExternalLink,
  Gauge,
  KeyRound,
  Layers,
  LayoutDashboard,
  LogOut,
  Moon,
  Network,
  RefreshCw,
  Sun,
  Waypoints,
} from 'lucide-react'
import { AdminApiError, adminApi } from './api'
import { SignIn } from './components/SignIn'
import { BenchmarksScreen } from './screens/BenchmarksScreen'
import { BundlesScreen } from './screens/BundlesScreen'
import { DocsScreen } from './screens/DocsScreen'
import { EnginesScreen } from './screens/EnginesScreen'
import { OverviewScreen, type NavTab } from './screens/OverviewScreen'
import { TokensScreen } from './screens/TokensScreen'
import { applyTheme, readLang, readTheme, readToken, writeLang, writeToken, type Lang, type ThemeMode } from './session'
import type { ArbiterAnswer, BenchmarksAnswer, Bundle, DocsAnswer, EndpointsAnswer, TokensAnswer } from './types'

const TAB_META: Record<NavTab, { labelJa: string; labelEn: string; descJa: string; descEn: string }> = {
  overview: {
    labelJa: '概要',
    labelEn: 'Overview',
    descJa: 'システム全体の稼働状況・GPU メモリ・処理待ちを一目で確認できます。',
    descEn: 'System health, GPU memory usage, and request queues at a glance.',
  },
  engines: {
    labelJa: 'AI エンジン',
    labelEn: 'AI Engines',
    descJa: '接続先の LLM・画像・動画・音声エンジンの登録と状態確認を行います。',
    descEn: 'Register and monitor LLMs, image/video generators, and speech engines.',
  },
  bundles: {
    labelJa: 'バンドル',
    labelEn: 'Bundles',
    descJa: '複数のエンジンを 1 つの仮想モデル名にまとめて負荷分散・切り替えを行います。',
    descEn: 'Group multiple engines under one virtual model name.',
  },
  tokens: {
    labelJa: 'API トークン',
    labelEn: 'API Tokens',
    descJa: 'アプリごとの API キー発行と利用権限・制限の管理を行います。',
    descEn: 'Issue application API keys and manage permissions & quotas.',
  },
  benchmarks: {
    labelJa: 'ベンチマーク',
    labelEn: 'Benchmarks',
    descJa: '各エンジンの実測速度・スループットを計測して比較します。',
    descEn: 'Measure and compare engine response speed and throughput.',
  },
  docs: {
    labelJa: 'API ガイド',
    labelEn: 'API Guide',
    descJa: 'AI-Router の API 仕様やバックエンドプロトコルを確認できます。',
    descEn: 'Browse AI-Router API and backend protocol documentation.',
  },
}

export const App: React.FC = () => {
  const [token, setToken] = useState<string>(() => readToken())
  const [theme, setTheme] = useState<ThemeMode>(() => readTheme())
  const [lang, setLang] = useState<Lang>(() => readLang())
  const [tab, setTab] = useState<NavTab>('overview')

  const [endpoints, setEndpoints] = useState<EndpointsAnswer | null>(null)
  const [arbiter, setArbiter] = useState<ArbiterAnswer | null>(null)
  const [tokens, setTokens] = useState<TokensAnswer | null>(null)
  const [bundles, setBundles] = useState<Bundle[]>([])
  const [benchmarks, setBenchmarks] = useState<BenchmarksAnswer | null>(null)
  const [docs, setDocs] = useState<DocsAnswer | null>(null)
  const [loading, setLoading] = useState(false)
  const [loadError, setLoadError] = useState<string | null>(null)

  useEffect(() => {
    applyTheme(theme)
  }, [theme])

  const api = useMemo(() => (token ? adminApi(token) : null), [token])

  const signOut = useCallback(() => {
    writeToken('')
    setToken('')
    setEndpoints(null)
    setArbiter(null)
    setTokens(null)
    setBundles([])
    setBenchmarks(null)
    setDocs(null)
  }, [])

  const refresh = useCallback(async () => {
    if (!api) return
    setLoading(true)
    setLoadError(null)
    try {
      const [ep, arb, tok, bun, bench] = await Promise.all([
        api.endpoints(),
        api.arbiter(),
        api.tokens(),
        api.bundles(),
        api.benchmarks(),
      ])
      setEndpoints(ep)
      setArbiter(arb)
      setTokens(tok)
      setBundles(bun.bundles)
      setBenchmarks(bench)
    } catch (err) {
      if (err instanceof AdminApiError && (err.status === 401 || err.status === 403)) {
        signOut()
        return
      }
      setLoadError(err instanceof AdminApiError ? err.detail ?? err.code : 'Failed to load data')
    } finally {
      setLoading(false)
    }
  }, [api, signOut])

  useEffect(() => {
    if (!api) return
    void refresh()
    const timer = window.setInterval(() => {
      void refresh()
    }, 10000)
    return () => window.clearInterval(timer)
  }, [api, refresh])

  useEffect(() => {
    if (!api || tab !== 'docs' || docs !== null) return
    api.docs().then(setDocs).catch(() => {})
  }, [api, tab, docs])

  const handleSignIn = (newToken: string) => {
    writeToken(newToken)
    setToken(newToken)
  }

  const toggleLang = () => {
    const next: Lang = lang === 'ja' ? 'en' : 'ja'
    setLang(next)
    writeLang(next)
  }

  if (!token || !api) {
    return <SignIn lang={lang} onSuccess={handleSignIn} />
  }

  const ja = lang === 'ja'
  const meta = TAB_META[tab]
  const downCount = (endpoints?.status ?? []).filter((s) => s.liveness === 'down').length

  return (
    <div className="beta-shell">
      <aside className="beta-sidebar">
        <div className="beta-brand">
          <div className="beta-brand-mark">
            <Waypoints size={18} aria-hidden="true" />
          </div>
          <div>
            <div className="beta-brand-title">
              AI-Router
              <span className="beta-brand-badge">Beta</span>
            </div>
            <div style={{ fontSize: 11, color: 'var(--text-faint)' }}>Control Studio</div>
          </div>
        </div>

        <nav className="beta-nav" aria-label="Navigation">
          <div className="beta-nav-group-label">{ja ? 'モニター' : 'Monitor'}</div>
          <button type="button" className={`beta-nav-item ${tab === 'overview' ? 'is-active' : ''}`} onClick={() => setTab('overview')}>
            <LayoutDashboard size={17} />
            <span>{ja ? TAB_META.overview.labelJa : TAB_META.overview.labelEn}</span>
          </button>
          <button type="button" className={`beta-nav-item ${tab === 'benchmarks' ? 'is-active' : ''}`} onClick={() => setTab('benchmarks')}>
            <Gauge size={17} />
            <span>{ja ? TAB_META.benchmarks.labelJa : TAB_META.benchmarks.labelEn}</span>
          </button>

          <div className="beta-nav-group-label">{ja ? '構成・管理' : 'Configure'}</div>
          <button type="button" className={`beta-nav-item ${tab === 'engines' ? 'is-active' : ''}`} onClick={() => setTab('engines')}>
            <Network size={17} />
            <span>{ja ? TAB_META.engines.labelJa : TAB_META.engines.labelEn}</span>
            <span className="beta-nav-badge" style={downCount > 0 ? { background: 'var(--danger)', color: '#fff' } : undefined}>
              {endpoints?.rows.length ?? 0}
            </span>
          </button>
          <button type="button" className={`beta-nav-item ${tab === 'bundles' ? 'is-active' : ''}`} onClick={() => setTab('bundles')}>
            <Layers size={17} />
            <span>{ja ? TAB_META.bundles.labelJa : TAB_META.bundles.labelEn}</span>
            <span className="beta-nav-badge">{bundles.length}</span>
          </button>
          <button type="button" className={`beta-nav-item ${tab === 'tokens' ? 'is-active' : ''}`} onClick={() => setTab('tokens')}>
            <KeyRound size={17} />
            <span>{ja ? TAB_META.tokens.labelJa : TAB_META.tokens.labelEn}</span>
            <span className="beta-nav-badge">{(tokens?.tokens ?? []).filter((t) => t.revoked_at == null).length}</span>
          </button>

          <div className="beta-nav-group-label">{ja ? 'リファレンス' : 'Reference'}</div>
          <button type="button" className={`beta-nav-item ${tab === 'docs' ? 'is-active' : ''}`} onClick={() => setTab('docs')}>
            <BookOpen size={17} />
            <span>{ja ? TAB_META.docs.labelJa : TAB_META.docs.labelEn}</span>
          </button>
        </nav>

        <div className="beta-sidebar-footer">
          <a href="/ui/" className="btn btn-sm" style={{ justifyContent: 'space-between' }}>
            <span>{ja ? '現行 UI (/ui/) へ' : 'Classic UI (/ui/)'}</span>
            <ExternalLink size={13} />
          </a>
          <div style={{ display: 'flex', gap: 6 }}>
            <button type="button" className="btn btn-sm" style={{ flex: 1 }} onClick={toggleLang}>
              {lang === 'ja' ? 'English' : '日本語'}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              aria-label="Toggle theme"
              onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
            >
              {theme === 'dark' ? <Sun size={14} /> : <Moon size={14} />}
            </button>
            <button type="button" className="btn btn-sm btn-danger" aria-label="Sign out" onClick={signOut}>
              <LogOut size={14} />
            </button>
          </div>
        </div>
      </aside>

      <div className="beta-main-wrap">
        <header className="beta-topbar">
          <div>
            <h1 className="beta-topbar-title">{ja ? meta.labelJa : meta.labelEn}</h1>
            <p className="beta-topbar-sub">{ja ? meta.descJa : meta.descEn}</p>
          </div>
          <div className="beta-topbar-actions">
            <button type="button" className="btn btn-sm" disabled={loading} onClick={() => void refresh()}>
              <RefreshCw size={13} />
              <span>{loading ? (ja ? '更新中…' : 'Refreshing…') : ja ? '最新の状態に更新' : 'Refresh'}</span>
            </button>
          </div>
        </header>

        <main className="beta-content">
          {loadError && <div className="banner banner-danger">{loadError}</div>}

          {tab === 'overview' && (
            <OverviewScreen
              lang={lang}
              endpoints={endpoints}
              arbiter={arbiter}
              tokens={tokens}
              loading={loading}
              onNavigate={setTab}
            />
          )}
          {tab === 'engines' && (
            <EnginesScreen lang={lang} api={api} data={endpoints} onChanged={() => void refresh()} />
          )}
          {tab === 'bundles' && (
            <BundlesScreen
              lang={lang}
              api={api}
              bundles={bundles}
              endpoints={endpoints?.rows ?? []}
              onChanged={() => void refresh()}
            />
          )}
          {tab === 'tokens' && (
            <TokensScreen lang={lang} api={api} tokens={tokens?.tokens ?? []} onChanged={() => void refresh()} />
          )}
          {tab === 'benchmarks' && (
            <BenchmarksScreen lang={lang} api={api} data={benchmarks} onRefresh={() => void refresh()} />
          )}
          {tab === 'docs' && <DocsScreen lang={lang} pages={docs?.pages ?? []} />}
        </main>
      </div>
    </div>
  )
}
