import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { KeyRound, LogOut, Moon, Network, Sun, Gauge, Layers } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { ShortcutProvider } from '@rag-system/ui-kit/shortcuts'
import { ThemeProvider, useTheme } from '@rag-system/ui-kit/theme'
import { adminApi } from './api/client'
import { SessionContext } from './SessionContext'
import { LANGUAGES, setOwnLanguage } from './i18n'
import type { Language } from './i18n'
import { TABS, hrefOf, useTab } from './hashTab'
import type { Tab } from './hashTab'
import { readToken, writeToken } from './session'
import SignIn from './screens/SignIn'
import TokensScreen from './screens/tokens/TokensScreen'
import EndpointsScreen from './screens/endpoints/EndpointsScreen'
import BundlesScreen from './screens/bundles/BundlesScreen'
import ArbiterScreen from './screens/arbiter/ArbiterScreen'
import styles from './App.module.css'

const TAB_ICONS: Record<Tab, LucideIcon> = { tokens: KeyRound, endpoints: Network, bundles: Layers, arbiter: Gauge }

const SCREENS: Record<Tab, React.FC> = {
  tokens: TokensScreen,
  endpoints: EndpointsScreen,
  bundles: BundlesScreen,
  arbiter: ArbiterScreen,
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
  const Screen = SCREENS[tab]
  return (
    <div className={styles.shell}>
      <header className={styles.header}>
        <h1 className={styles.brand}>AI-Router</h1>
        <nav className={styles.nav} aria-label={t('admin.shell.sections')}>
          {TABS.map((name) => {
            const Icon = TAB_ICONS[name]
            return (
              <a key={name} href={hrefOf(name)} className={`ui-tab-btn ${styles.tab} ${tab === name ? 'is-active' : ''}`} aria-current={tab === name ? 'page' : undefined}>
                <Icon size={16} aria-hidden="true" />
                {t(`admin.tabs.${name}`)}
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
      </header>
      <main className={styles.main}>
        <Screen />
      </main>
    </div>
  )
}

/**
 * The admin screen: asks for the admin's token, keeps it for the tab, and
 * shows the four screens (tokens, endpoints, bundles, the arbiter). A call the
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
    <ShortcutProvider>
      <SignedIn />
    </ShortcutProvider>
  </ThemeProvider>
)

export default App
