import en from './en.json';
import ja from './ja.json';

/**
 * The kit's own words, one tree per language, in the app's `translation`
 * namespace under the same keys the components ask for (`common.close`,
 * `shortcuts.title`, `preview.markdown.enlarge`, …). The kit does not start
 * i18next: an app adds the trees to its own, without replacing what it
 * already says:
 *
 *     i18n.addResourceBundle('ja', 'translation', resources.ja, true, false);
 *
 * Every key a kit component asks for is here (a test of the app reads the kit's
 * sources against its catalogs), so an app that adds this bundle shows no raw key.
 */
export const resources = { en, ja } as const;
