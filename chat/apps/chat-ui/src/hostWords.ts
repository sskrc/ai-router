import type { ChatHost, ChatHostWords } from './chatHost';

/** The language an app's words are kept in for a screen's language: Japanese, else English. */
export const wordsLanguage = (language: string): 'ja' | 'en' => (language.toLowerCase().startsWith('ja') ? 'ja' : 'en');

/**
 * The app's own words for `key` in the screen's language, with `{{name}}` filled
 * in, or undefined when the app gave none (the caller then says the chat's
 * general one, `chat.attachments.save` and the like).
 */
export const hostWord = (host: Pick<ChatHost, 'words'>, language: string, key: keyof ChatHostWords, name = ''): string | undefined => (
    host.words?.[wordsLanguage(language)]?.[key]?.replaceAll('{{name}}', () => name)
);
