import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BookOpen, Box, Gauge, KeyRound, LayoutDashboard, LogOut, Moon, Sun, Waypoints } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { ThemeProvider } from './theme/ThemeProvider'
import { useTheme } from './theme/ThemeContext'
import { adminApi } from './api/client'
import { SessionContext } from './SessionContext'
import { LANGUAGES, setOwnLanguage } from './i18n'
import type { Language } from './i18n'
import { MAIN_TABS, TABS, hrefOf, useTab } from './hashTab'
import type { Tab } from './hashTab'
import { readToken, writeToken } from './session'
import SignIn from './screens/SignIn'
import { UnsavedContext } from './UnsavedContext'
import type { UnsavedKey } from './UnsavedContext'
import DashboardScreen from './screens/dashboard/DashboardScreen'
import TokensScreen from './screens/tokens/TokensScreen'
import EndpointsScreen from './screens/endpoints/EndpointsScreen'
import BundlesScreen from './screens/bundles/BundlesScreen'
import DocsScreen from './screens/docs/DocsScreen'
import BenchmarkScreen from './screens/benchmark/BenchmarkScreen'
import styles from './App.module.css'

const TAB_ICONS: Record<Tab, LucideIcon> = {
  status: LayoutDashboard,
  models: Box,
  tokens: KeyRound,
  benchmark: Gauge,
  docs: BookOpen,
}

const ThemeButton: React.FC = () => {
  const { t } = useTranslation()
  const { theme, toggleTheme } = useTheme()
  const label = t(theme === 'dark' ? 'admin.shell.toLight' : 'admin.shell.toDark')
  const Icon = theme === 'dark' ? Sun : Moon
  return (
    <button type="button" className="ui-icon-button" aria-label={label} title={label} onClick={toggleTheme}>
      <Icon size={16} aria-hidden="true" />
    </button>
  )
}

const LanguageButtons: React.FC = () => {
  const { i18n, t } = useTranslation()
  return (
    <div className={styles.languages} role="group" aria-label={t('admin.shell.language')}>
      {LANGUAGES.map((language: Language) => (
        <button key={language} type="button" className={`ui-tab-btn ${i18n.language === language ? 'is-active' : ''}`} aria-pressed={i18n.language === language} onClick={() => setOwnLanguage(language)}>
          {t(`admin.shell.languages.${language}`)}
        </button>
      ))}
    </div>
  )
}

/** Where the page has been: the screen now shown, the ones shown at least once, and how many times each was entered. */
interface Visits {
  tab: Tab
  seen: ReadonlySet<Tab>
  entered: Record<Tab, number>
}

const Shell: React.FC<{ signOut: () => void }> = ({ signOut }) => {
  const { t } = useTranslation()
  const tab = useTab()
  const [visits, setVisits] = useState<Visits>(() => ({ tab, seen: new Set([tab]), entered: { ...Object.fromEntries(TABS.map((name) => [name, 0])), [tab]: 1 } as Record<Tab, number> }))
  if (visits.tab !== tab) setVisits({ tab, seen: new Set(visits.seen).add(tab), entered: { ...visits.entered, [tab]: visits.entered[tab] + 1 } })

  const [unsaved, setUnsaved] = useState<Record<UnsavedKey, boolean>>({ endpoints: false, bundles: false })
  const report = useCallback((key: UnsavedKey, dirty: boolean) => setUnsaved((previous) => (previous[key] === dirty ? previous : { ...previous, [key]: dirty })), [])
  const unsavedContext = useMemo(() => ({ report }), [report])
  const anyUnsaved = unsaved.endpoints || unsaved.bundles
  // Closing or reloading the page would lose the edits the kept screens hold: the browser asks first.
  useEffect(() => {
    if (!anyUnsaved) return undefined
    const ask = (event: BeforeUnloadEvent) => {
      event.preventDefault()
      event.returnValue = ''
    }
    window.addEventListener('beforeunload', ask)
    return () => window.removeEventListener('beforeunload', ask)
  }, [anyUnsaved])

  return (
    <UnsavedContext.Provider value={unsavedContext}>
      <div className={styles.shell}>
        <aside className={styles.sidebar}>
          <div className={styles.brand}>
            <span className={styles.logo}><Waypoints size={18} aria-hidden="true" /></span>
            <h1 className={styles.brandName}>AI-Router</h1>
          </div>
          <nav className={styles.nav} aria-label={t('admin.shell.sections')}>
            {TABS.map((name) => {
              const Icon = TAB_ICONS[name]
              const dirty = name === 'models' ? unsaved.endpoints || unsaved.bundles : false
              const firstTool = name === TABS.find((one) => !MAIN_TABS.includes(one))
              return (
                <a key={name} href={hrefOf(name)} className={`${styles.tab} ${MAIN_TABS.includes(name) ? '' : styles.tool} ${firstTool ? styles.firstTool : ''} ${tab === name ? styles.tabActive : ''}`} aria-current={tab === name ? 'page' : undefined}>
                  <Icon size={18} aria-hidden="true" />
                  <span>{t(`admin.tabs.${name}`)}</span>
                  {dirty && <span className={styles.unsaved} role="img" aria-label={t('admin.shell.unsaved')} title={t('admin.shell.unsaved')} />}
                </a>
              )
            })}
          </nav>
          <div className={styles.controls}>
            <LanguageButtons />
            <ThemeButton />
            <button type="button" className="ui-icon-button" aria-label={t('admin.shell.signOut')} title={t('admin.shell.signOut')} onClick={signOut}>
              <LogOut size={16} aria-hidden="true" />
            </button>
          </div>
        </aside>
        <main className={styles.main}>
          {tab === 'status' && <DashboardScreen />}
          {tab === 'tokens' && <TokensScreen />}
          {tab === 'docs' && <DocsScreen />}
          {tab === 'benchmark' && <BenchmarkScreen />}
          {visits.seen.has('models') && (
            <div hidden={tab !== 'models'}>
              <EndpointsScreen active={tab === 'models'} />
              <BundlesScreen visit={visits.entered.models} />
            </div>
          )}
        </main>
      </div>
    </UnsavedContext.Provider>
  )
}

/**
 * The admin screen: asks for the admin's token, keeps it for the tab, and
 * shows the screens (the status, the models, the tokens, the benchmark, the docs). A call the
 * router answers 401 signs out: the token was revoked or is not one.
 */
const SignedIn: React.FC = () => {
  const [token, setToken] = useState<string | null>(readToken)
  const session = useMemo(() => {
    if (token === null) return null
    const signOut = () => {
      writeToken(null)
      setToken(null)
    }
    const fetcher: typeof fetch = async (...args) => {
      const response = await fetch(...args)
      if (response.status === 401) signOut()
      return response
    }
    return { api: adminApi(token, fetcher), signOut }
  }, [token])

  if (!session) {
    return (
      <SignIn
        onSignedIn={(accepted) => {
          writeToken(accepted)
          setToken(accepted)
        }}
      />
    )
  }
  return (
    <SessionContext.Provider value={session}>
      <Shell signOut={session.signOut} />
    </SessionContext.Provider>
  )
}

const App: React.FC = () => (
  <ThemeProvider>
    <SignedIn />
  </ThemeProvider>
)

export default App
