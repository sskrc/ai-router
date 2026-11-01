import { resources as kit } from '@rag-system/ui-kit/locales';
import { resources as chat } from './locales';

/** Two trees of words as one: a key both name is the second's (the bundles share none, `locales.test.ts`). */
const merged = (first: unknown, second: unknown): Record<string, unknown> => {
    const out: Record<string, unknown> = { ...(first as Record<string, unknown>) };
    for (const [key, value] of Object.entries(second as Record<string, unknown>)) {
        const before = out[key];
        out[key] = typeof value === 'object' && value !== null && typeof before === 'object' && before !== null ? merged(before, value) : value;
    }
    return out;
};

/**
 * The words `<ai-chat>` starts i18next with: the kit's and the chat's, in the
 * `translation` namespace of i18next's `resources`. An app that holds the chat
 * as a component adds the two bundles to its own i18next instead
 * (`locales/index.ts`); the element keeps an instance of its own, so a page
 * with no i18next has one, and a page with its own does not change.
 */
export const elementResources = {
    en: { translation: merged(kit.en, chat.en) },
    ja: { translation: merged(kit.ja, chat.ja) },
} as const;

/** The languages the words are written in, as `locale` may name them. */
export const ELEMENT_LANGUAGES = ['en', 'ja'] as const;
export type ElementLanguage = (typeof ELEMENT_LANGUAGES)[number];
