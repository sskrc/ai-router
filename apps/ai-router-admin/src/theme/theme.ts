/**
 * Theme preference resolution, free of React so the pre-paint script (assets/theme-init.js) and the
 * provider agree on one set of rules. `themeInit.test.ts` holds that script's copy of the table to this one.
 */

/** What the OS appearance setting can say. */
export type ColorScheme = 'light' | 'dark'

/**
 * Every theme the screen can paint, most-default first: `id` is stamped on `<html data-theme>` and is
 * what a `[data-theme='…']` block in styles/tokens.css keys off; `scheme` is the OS appearance it answers for.
 */
export const THEMES = [
  { id: 'dark', scheme: 'dark' },
  { id: 'light', scheme: 'light' },
] as const satisfies readonly { id: string; scheme: ColorScheme }[]

/** What is actually painted. */
export type ResolvedTheme = (typeof THEMES)[number]['id']

export const THEME_IDS: readonly ResolvedTheme[] = THEMES.map((theme) => theme.id)

/** What the person chose. 'system' is not a theme; it defers to the device. */
export type ThemePreference = 'system' | ResolvedTheme

export const THEME_STORAGE_KEY = 'ai-router-admin-theme'

/** What 'system' resolves to when the device tells us nothing. */
export const DEFAULT_THEME: ResolvedTheme = 'dark'

/** Both sides are asked, so "no answer" stays distinguishable from "dark". */
const SCHEME_QUERIES: readonly (readonly [ColorScheme, string])[] = [
  ['dark', '(prefers-color-scheme: dark)'],
  ['light', '(prefers-color-scheme: light)'],
]

export const isThemePreference = (value: unknown): value is ThemePreference => value === 'system' || (typeof value === 'string' && (THEME_IDS as readonly string[]).includes(value))

/** Reads the stored preference. Storage can throw (private mode, blocked site data). */
export const readStoredPreference = (): ThemePreference => {
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY)
    return isThemePreference(stored) ? stored : 'system'
  } catch {
    return 'system'
  }
}

export const writeStoredPreference = (preference: ThemePreference): void => {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, preference)
  } catch {
    // Persisting is a convenience; the choice still applies to this page.
  }
}

const matches = (query: string): boolean => {
  try {
    return typeof window.matchMedia === 'function' && window.matchMedia(query).matches
  } catch {
    return false
  }
}

/**
 * Reads the device appearance. Asks the dark and light queries separately instead of treating "not light" as dark:
 * a browser without the feature answers false to both, and that silence falls back to DEFAULT_THEME.
 */
export const systemTheme = (): ResolvedTheme => {
  for (const [scheme, query] of SCHEME_QUERIES) {
    if (matches(query)) return THEMES.find((theme) => theme.scheme === scheme)?.id ?? DEFAULT_THEME
  }
  return DEFAULT_THEME
}

/** Subscribes to device appearance changes, returning an unsubscribe. The lists are held in the closure (WebKit collects an unreferenced one). */
export const watchSystemTheme = (onChange: () => void): (() => void) => {
  if (typeof window.matchMedia !== 'function') return () => {}
  const lists = SCHEME_QUERIES.map(([, query]) => {
    try {
      return window.matchMedia(query)
    } catch {
      return null
    }
  })
  for (const list of lists) list?.addEventListener('change', onChange)
  return () => {
    for (const list of lists) list?.removeEventListener('change', onChange)
  }
}

export const resolveTheme = (preference: ThemePreference): ResolvedTheme => (preference === 'system' ? systemTheme() : preference)

/** The theme a plain toggle moves to: the next row of THEMES, wrapping. */
export const nextTheme = (current: ResolvedTheme): ResolvedTheme => THEME_IDS[(THEME_IDS.indexOf(current) + 1) % THEME_IDS.length] ?? DEFAULT_THEME

/** Stamps the resolved theme on `<html>`: the attribute, not a class, is what the token blocks key off. */
export const applyTheme = (theme: ResolvedTheme): void => {
  document.documentElement.dataset.theme = theme
}
