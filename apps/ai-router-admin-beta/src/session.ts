const TOKEN_KEY = 'ai_router_admin_token'
const THEME_KEY = 'ai_router_beta_theme'
const LANG_KEY = 'ai_router_beta_lang'

export type ThemeMode = 'dark' | 'light'
export type Lang = 'ja' | 'en'

export const readToken = (): string => {
  try {
    return window.sessionStorage.getItem(TOKEN_KEY) ?? ''
  } catch {
    return ''
  }
}

export const writeToken = (token: string): void => {
  try {
    if (token) {
      window.sessionStorage.setItem(TOKEN_KEY, token)
    } else {
      window.sessionStorage.removeItem(TOKEN_KEY)
    }
  } catch {
    // ignore storage failures
  }
}

export const readTheme = (): ThemeMode => {
  try {
    const saved = window.localStorage.getItem(THEME_KEY)
    if (saved === 'dark' || saved === 'light') return saved
  } catch {
    // ignore
  }
  return window.matchMedia?.('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
}

export const applyTheme = (theme: ThemeMode): void => {
  document.documentElement.setAttribute('data-theme', theme)
  try {
    window.localStorage.setItem(THEME_KEY, theme)
  } catch {
    // ignore
  }
}

export const readLang = (): Lang => {
  try {
    const saved = window.localStorage.getItem(LANG_KEY)
    if (saved === 'ja' || saved === 'en') return saved
  } catch {
    // ignore
  }
  return navigator.language.toLowerCase().startsWith('ja') ? 'ja' : 'en'
}

export const writeLang = (lang: Lang): void => {
  try {
    window.localStorage.setItem(LANG_KEY, lang)
  } catch {
    // ignore
  }
}
