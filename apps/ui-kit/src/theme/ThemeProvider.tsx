import { useCallback, useEffect, useMemo, useSyncExternalStore, useState, type ReactNode } from 'react';
import { ThemeContext, type ThemeContextValue } from './ThemeContext';
import {
  applyTheme,
  nextTheme,
  readStoredPreference,
  resolveTheme,
  watchSystemTheme,
  writeStoredPreference,
  type ThemePreference,
} from './theme';

/**
 * Subscribes to the OS appearance setting. Only 'system' needs it: an explicit
 * choice must not be overridden when the user flips their desktop appearance,
 * so for light/dark this returns a no-op unsubscribe and the snapshot is
 * constant. The media plumbing lives in theme.ts so the query strings have one
 * owner.
 */
const subscribeToSystemTheme = (preference: ThemePreference) => (onChange: () => void) =>
  preference === 'system' ? watchSystemTheme(onChange) : () => {};

export const ThemeProvider = ({ children }: { children: ReactNode }) => {
  const [preference, setPreferenceState] = useState<ThemePreference>(readStoredPreference);

  // Derived from the media query rather than mirrored into state, so flipping
  // the OS appearance cannot leave a stale theme behind.
  const subscribe = useMemo(() => subscribeToSystemTheme(preference), [preference]);
  const getSnapshot = useCallback(() => resolveTheme(preference), [preference]);
  const theme = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const setPreference = useCallback((next: ThemePreference) => {
    setPreferenceState(next);
    writeStoredPreference(next);
  }, []);

  const toggleTheme = useCallback(() => {
    setPreference(nextTheme(resolveTheme(readStoredPreference())));
  }, [setPreference]);

  const value = useMemo<ThemeContextValue>(
    () => ({ preference, theme, setPreference, toggleTheme }),
    [preference, theme, setPreference, toggleTheme],
  );

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
};
