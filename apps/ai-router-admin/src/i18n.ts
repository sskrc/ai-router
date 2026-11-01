import i18n from 'i18next'
import { initReactI18next } from 'react-i18next'
import en from './locales/en.json'
import ja from './locales/ja.json'
import { resources as uiKit } from '@rag-system/ui-kit/locales'
import { settings as jaSettings, setup as jaSetup } from '@rag-web/locales/ja/translation.json'
import { settings as enSettings, setup as enSetup } from '@rag-web/locales/en/translation.json'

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

/**
 * The words the endpoint screen of the web app (`@rag-web/components/Config/AiBackends`,
 * reused until step C5 takes it out of the web app) reads, taken from that
 * app's own translation files so the two say one thing: its row editor, and
 * the sentence for a key that is set. Nothing else of those files is shipped.
 * Three sentences of it speak of the web app's environment variables
 * (`OPENAI_API_KEY` as the key of an empty row), which the router does not
 * read: this screen's own (`admin.reusedText`) take their place.
 */
const reused = (settings: typeof jaSettings, setup: typeof jaSetup, own: typeof ja.admin.reusedText) => ({
  settings: { aiBackends: { ...settings.aiBackends, apiKey: { ...settings.aiBackends.apiKey, ...own.apiKey } } },
  setup: { fields: { secretConfigured: setup.fields.secretConfigured } },
})

void i18n.use(initReactI18next).init({
  resources: {
    ja: { translation: { ...uiKit.ja, ...ja, ...reused(jaSettings, jaSetup, ja.admin.reusedText) } },
    en: { translation: { ...uiKit.en, ...en, ...reused(enSettings, enSetup, en.admin.reusedText) } },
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
