import en from './en.json';
import ja from './ja.json';

/**
 * The chat's own words, one tree per language, in the app's `translation`
 * namespace under the keys its components ask for (`chat.*`, and
 * `media.blocked.*` for the microphone and camera). The chat does not start
 * i18next: an app adds the trees to its own, without replacing what it
 * already says, after the kit's:
 *
 *     i18n.addResourceBundle('ja', 'translation', resources.ja, true, false);
 *
 * The words the chat shares with the rest of the app (`common.*`, the
 * player's `preview.*`) are the kit's (`@rag-system/ui-kit/locales`). A test
 * of the package reads every key the chat asks for against the two bundles.
 */
export const resources = { en, ja } as const;
