/**
 * Theme preference resolution, kept free of React so the pre-paint bootstrap in
 * index.html and the provider agree on one set of rules.
 *
 * The module is written around THEMES below rather than around the two words
 * "light" and "dark": every list, type and lookup here is derived from it, so a
 * third theme is a row in that table plus a matching `[data-theme='…']` block
 * in index.css. Nothing in the app enumerates themes by hand — the settings
 * picker maps over THEME_PREFERENCES, and `themeBootstrap.test.ts` holds the
 * copy of the table in index.html to the copy here.
 */

/** What the OS appearance setting can say. Not a theme — a theme answers for one. */
export type ColorScheme = 'light' | 'dark';

export type ThemeDefinition = {
  /**
   * Stamped on `<html data-theme>`, stored as the preference, and the value a
   * `[data-theme='…']` block in index.css keys off. Lowercase and hyphenless
   * so it can be used unescaped in a selector and as an i18n key suffix.
   */
  readonly id: string;
  /**
   * The OS appearance this theme answers for when the preference is 'system'.
   * The first theme claiming a scheme wins, so the order of THEMES is the
   * order of preference — a later 'sepia' with scheme 'light' is selectable,
   * but 'light' stays what a light device gets by default.
   */
  readonly scheme: ColorScheme;
};

/**
 * Every theme the app can paint, most-default first.
 *
 * Dark is first because it is what silence resolves to (see DEFAULT_THEME) and
 * because `:root` carries the dark values, which is what a no-JS first paint
 * gets. Adding a theme here without adding its token block to index.css leaves
 * it resolving to the `:root` dark palette rather than breaking — but
 * `tokens.test.ts` fails, which is the intended way to find out.
 */
export const THEMES = [
  { id: 'dark', scheme: 'dark' },
  { id: 'light', scheme: 'light' },
] as const satisfies readonly ThemeDefinition[];

/** What is actually painted: one of the THEMES ids. */
export type ResolvedTheme = (typeof THEMES)[number]['id'];

export const THEME_IDS: readonly ResolvedTheme[] = THEMES.map((theme) => theme.id);

/** What the user chose. 'system' is not a theme; it defers to the device. */
export type ThemePreference = 'system' | ResolvedTheme;

export const THEME_PREFERENCES: readonly ThemePreference[] = ['system', ...THEME_IDS];

export const THEME_STORAGE_KEY = 'rag-theme';

/**
 * What 'system' resolves to when the device tells us nothing. Everyone used
 * this app on a fixed dark shell before light existed, so silence keeps the
 * look they know - but silence is the only case that lands here.
 */
export const DEFAULT_THEME: ResolvedTheme = 'dark';

/** Both sides are asked, so "no answer" stays distinguishable from "dark". */
const SCHEME_QUERIES: readonly (readonly [ColorScheme, string])[] = [
  ['dark', '(prefers-color-scheme: dark)'],
  ['light', '(prefers-color-scheme: light)'],
];

/** The theme that answers for an OS appearance, or nothing if none claims it. */
export const themeForScheme = (scheme: ColorScheme): ResolvedTheme | undefined =>
  THEMES.find((theme) => theme.scheme === scheme)?.id;

/**
 * Which way round a theme is: light-on-dark or dark-on-light.
 *
 * This is what anything that paints outside CSS keys off - a three.js scene
 * background, a canvas fillStyle, the srcDoc of a sandboxed iframe, mermaid's
 * themeVariables. Those palettes cannot be derived from custom properties, so
 * they are written out per scheme rather than per theme: a theme added later
 * inherits a sensible pair by declaring which side it is on, instead of
 * turning every such table into a compile error.
 */
export const schemeOfTheme = (theme: ResolvedTheme): ColorScheme =>
  THEMES.find((known) => known.id === theme)?.scheme ?? 'dark';

export const isResolvedTheme = (value: unknown): value is ResolvedTheme =>
  typeof value === 'string' && (THEME_IDS as readonly string[]).includes(value);

export const isThemePreference = (value: unknown): value is ThemePreference =>
  typeof value === 'string' && (THEME_PREFERENCES as readonly string[]).includes(value);

/** Reads the stored preference. Storage can throw (private mode, blocked site data). */
export const readStoredPreference = (): ThemePreference => {
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isThemePreference(stored) ? stored : 'system';
  } catch {
    return 'system';
  }
};

export const writeStoredPreference = (preference: ThemePreference) => {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, preference);
  } catch {
    /* Persisting is a convenience; the in-memory choice still applies. */
  }
};

/** Guards every call: matchMedia is missing in old WebViews and can throw on a malformed query. */
const matches = (query: string): boolean => {
  try {
    return typeof window.matchMedia === 'function' && window.matchMedia(query).matches;
  } catch {
    return false;
  }
};

/**
 * Reads the device appearance.
 *
 * Asks the dark and light queries separately instead of treating "not light"
 * as dark. A browser that does not implement the feature - or reports the
 * legacy `no-preference` - answers false to *both*, and the old one-sided test
 * read that silence as a device that had asked for dark. Now silence falls back
 * to DEFAULT_THEME explicitly and a real answer is always honoured.
 */
export const systemTheme = (): ResolvedTheme => {
  for (const [scheme, query] of SCHEME_QUERIES) {
    if (matches(query)) return themeForScheme(scheme) ?? DEFAULT_THEME;
  }
  return DEFAULT_THEME;
};

/**
 * Subscribes to device appearance changes, returning an unsubscribe.
 *
 * Watches both queries for the same reason systemTheme asks both, and keeps the
 * MediaQueryList objects alive in the closure - WebKit collects an unreferenced
 * list and silently stops delivering events. `addListener` is the fallback for
 * Safari 13 and older WebViews, where `addEventListener` on a MediaQueryList
 * throws; letting that throw would take down the commit that subscribed.
 */
export const watchSystemTheme = (onChange: () => void): (() => void) => {
  if (typeof window.matchMedia !== 'function') return () => {};

  const lists = SCHEME_QUERIES.map(([, query]) => {
    try {
      return window.matchMedia(query);
    } catch {
      return null;
    }
  });

  const detach = lists.map((list) => {
    if (!list) return () => {};
    if (typeof list.addEventListener === 'function') {
      list.addEventListener('change', onChange);
      return () => list.removeEventListener('change', onChange);
    }
    if (typeof list.addListener === 'function') {
      list.addListener(onChange);
      return () => list.removeListener(onChange);
    }
    return () => {};
  });

  return () => detach.forEach((off) => off());
};

export const resolveTheme = (preference: ThemePreference): ResolvedTheme =>
  preference === 'system' ? systemTheme() : preference;

/**
 * The theme a plain toggle moves to: the next row of THEMES, wrapping.
 *
 * With two themes this is the light <-> dark switch it has always been. With
 * more it becomes a cycle, which is the only thing a single control can mean;
 * choosing a specific theme is the settings picker's job.
 */
export const nextTheme = (current: ResolvedTheme): ResolvedTheme => {
  const at = THEME_IDS.indexOf(current);
  return THEME_IDS[(at + 1) % THEME_IDS.length] ?? DEFAULT_THEME;
};

/**
 * Stamps the resolved theme on <html>. The attribute - not a class - is what
 * index.css keys its token blocks off, at any depth, so a viewer subtree can
 * pin itself to one theme with the same attribute.
 */
export const applyTheme = (theme: ResolvedTheme) => {
  document.documentElement.dataset.theme = theme;
};
