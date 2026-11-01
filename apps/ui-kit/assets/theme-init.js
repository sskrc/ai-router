/*
 * Stamps the theme before first paint so a light-theme user never sees a
 * flash of the dark shell while the bundle loads. An app's index.html loads
 * this as a plain (not module, not deferred) script in <head>, so it runs
 * before the body is parsed.
 *
 * It is a file rather than an inline script so the page's CSP can say
 * `script-src 'self'` (spa-csp-2026-10-05.md).
 *
 * The one original is the kit's (`@rag-system/ui-kit/assets/theme-init.js`):
 * each app's Vite config serves it in dev and emits it into its build next to
 * the page (`themeInitPlugin`), so no app keeps a copy.
 *
 * The THEMES table and the resolution rules below are a copy of
 * src/theme/theme.ts, which cannot be imported here: this has to run before
 * the module graph loads, which is the whole point of it. The copy is held to
 * the original by src/theme/__tests__/themeInit.test.ts, so adding a theme in
 * theme.ts without adding it here fails the suite.
 */
(function () {
  /* [theme id, the OS appearance it answers for], most-default first. */
  var THEMES = [['dark', 'dark'], ['light', 'light']];
  var SCHEMES = ['dark', 'light'];
  var STORAGE_KEY = 'rag-theme';
  var DEFAULT_THEME = 'dark';

  var stored = null;
  try { stored = window.localStorage.getItem(STORAGE_KEY); } catch (e) { stored = null; }

  var theme = null;
  for (var i = 0; i < THEMES.length; i++) {
    if (THEMES[i][0] === stored) theme = stored;
  }

  if (!theme) {
    /* Ask each side separately: a browser without the feature (or reporting
       the legacy no-preference) answers false to every query, and only that
       silence may fall back to DEFAULT_THEME. Mirrors systemTheme(). */
    var ask = function (q) {
      try { return !!(window.matchMedia && window.matchMedia(q).matches); } catch (e) { return false; }
    };
    for (var s = 0; s < SCHEMES.length && !theme; s++) {
      if (!ask('(prefers-color-scheme: ' + SCHEMES[s] + ')')) continue;
      for (var t = 0; t < THEMES.length && !theme; t++) {
        if (THEMES[t][1] === SCHEMES[s]) theme = THEMES[t][0];
      }
      if (!theme) theme = DEFAULT_THEME;
    }
  }

  document.documentElement.dataset.theme = theme || DEFAULT_THEME;
})();
