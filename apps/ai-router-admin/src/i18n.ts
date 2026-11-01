import i18n from 'i18next'
import { initReactI18next } from 'react-i18next'
import en from './locales/en.json'
import ja from './locales/ja.json'
import { resources as uiKit } from '@rag-system/ui-kit/locales'

/** The languages the screen is written in. */
export const LANGUAGES = ['ja', 'en'] as const
export type Language = (typeof LANGUAGES)[number]

const KEY = 'ai-router-admin-language'

const asLanguage = (value: string | null | undefined): Language | null => {
  const primary = (value ?? '').trim().toLowerCase().split('-')[0]
  return (LANGUAGES as readonly string[]).includes(primary) ? (primary as Language) : null
}

/** The person's own choice, else the browser's, else Japanese. */
export const pickLanguage = (own: string | null | undefined, browser: string | null | undefined): Language => asLanguage(own) ?? asLanguage(browser) ?? 'ja'

const ownLanguage = (): string | null => {
  try {
    return localStorage.getItem(KEY)
  } catch {
    return null
  }
}

export const setOwnLanguage = (language: Language): void => {
  try {
    localStorage.setItem(KEY, language)
  } catch {
    // Applied for this page all the same.
  }
  void i18n.changeLanguage(language)
}

void i18n.use(initReactI18next).init({
  resources: {
    ja: { translation: { ...uiKit.ja, ...ja } },
    en: { translation: { ...uiKit.en, ...en } },
  },
  lng: pickLanguage(ownLanguage(), typeof navigator === 'undefined' ? null : navigator.language),
  fallbackLng: 'en',
  interpolation: { escapeValue: false },
})

export default i18n

// The page's own language, for a screen reader and the browser's hyphenation.
const stampLanguage = (language: string) => {
  document.documentElement.lang = language
}
stampLanguage(i18n.language)
i18n.on('languageChanged', stampLanguage)
