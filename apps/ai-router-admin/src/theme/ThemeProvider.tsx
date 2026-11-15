import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react'
import type { ReactNode } from 'react'
import { ThemeContext } from './ThemeContext'
import type { ThemeContextValue } from './ThemeContext'
import { applyTheme, nextTheme, readStoredPreference, resolveTheme, watchSystemTheme, writeStoredPreference } from './theme'
import type { ThemePreference } from './theme'

/** Only 'system' follows the OS: an explicit choice is not overridden when the desktop appearance flips. */
const subscribeTo = (preference: ThemePreference) => (onChange: () => void) => (preference === 'system' ? watchSystemTheme(onChange) : () => {})

export const ThemeProvider = ({ children }: { children: ReactNode }) => {
  const [preference, setPreferenceState] = useState<ThemePreference>(readStoredPreference)
  const subscribe = useMemo(() => subscribeTo(preference), [preference])
  const getSnapshot = useCallback(() => resolveTheme(preference), [preference])
  const theme = useSyncExternalStore(subscribe, getSnapshot, getSnapshot)

  useEffect(() => {
    applyTheme(theme)
  }, [theme])

  const setPreference = useCallback((next: ThemePreference) => {
    setPreferenceState(next)
    writeStoredPreference(next)
  }, [])
  const toggleTheme = useCallback(() => setPreference(nextTheme(theme)), [setPreference, theme])

  const value = useMemo<ThemeContextValue>(() => ({ preference, theme, setPreference, toggleTheme }), [preference, theme, setPreference, toggleTheme])
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>
}
