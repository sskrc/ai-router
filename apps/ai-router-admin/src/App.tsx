import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BookOpen, Box, Gauge, History, KeyRound, LayoutDashboard, LogOut, Moon, Sun, Waypoints } from 'lucide-react'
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
import ActivityScreen from './screens/activity/ActivityScreen'
import StatusScreen from './screens/status/StatusScreen'
import TokensScreen from './screens/tokens/TokensScreen'
import ModelsScreen from './screens/models/ModelsScreen'
import DocsScreen from './screens/docs/DocsScreen'
import BenchmarkScreen from './screens/benchmark/BenchmarkScreen'
import styles from './App.module.css'

const TAB_ICONS: Record<Tab, LucideIcon> = {
  status: LayoutDashboard,
  models: Box,
  tokens: KeyRound,
  activity: History,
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

const Shell: React.FC<{ signOut: () => void }> = ({ signOut }) => {
  const { t } = useTranslation()
  const tab = useTab()

  return (
    <div className={styles.shell}>
        <aside className={styles.sidebar}>
          <div className={styles.brand}>
            <span className={styles.logo}><Waypoints size={18} aria-hidden="true" /></span>
            <h1 className={styles.brandName}>AI-Router</h1>
          </div>
          <nav className={styles.nav} aria-label={t('admin.shell.sections')}>
            {TABS.map((name) => {
              const Icon = TAB_ICONS[name]
              const firstTool = name === TABS.find((one) => !MAIN_TABS.includes(one))
              return (
                <a key={name} href={hrefOf(name)} className={`${styles.tab} ${MAIN_TABS.includes(name) ? '' : styles.tool} ${firstTool ? styles.firstTool : ''} ${tab === name ? styles.tabActive : ''}`} aria-current={tab === name ? 'page' : undefined}>
                  <Icon size={18} aria-hidden="true" />
                  <span>{t(`admin.tabs.${name}`)}</span>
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
          {tab === 'status' && <StatusScreen />}
          {tab === 'tokens' && <TokensScreen />}
          {tab === 'activity' && <ActivityScreen />}
          {tab === 'docs' && <DocsScreen />}
          {tab === 'benchmark' && <BenchmarkScreen />}
          {tab === 'models' && <ModelsScreen />}
        </main>
    </div>
  )
}

/**
 * The admin screen: asks for the admin's token, keeps it for the tab, and
 * shows the screens (the status, the models, the tokens, the activity, the benchmark, the docs). A call the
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
