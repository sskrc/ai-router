import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { DEFAULT_THEME, THEMES, THEME_STORAGE_KEY } from '../theme';

/**
 * assets/theme-init.js carries a hand-written copy of the theme table.
 *
 * It has to: the script stamps `data-theme` before the module graph loads,
 * which is the only way a light-theme user avoids a flash of the dark shell,
 * and nothing importable exists that early. A copy that nobody checks is a
 * copy that drifts - the failure mode being that a theme added in theme.ts
 * works after hydration and flashes dark before it, which looks like a
 * rendering glitch rather than a missing table row.
 *
 * The script is the kit's one original (an app serves it through its Vite
 * config and keeps no copy of it), so this is the one place the table is held.
 * It is read as text rather than executed: jsdom would run it, but the thing
 * worth pinning is the *table*, not the behaviour, and behaviour already has
 * theme.test.ts.
 */

const script = readFileSync(fileURLToPath(new URL('../../../assets/theme-init.js', import.meta.url)), 'utf8');

/** `var NAME = 'value';` */
const literal = (name: string): string | null =>
    script.match(new RegExp(`var\\s+${name}\\s*=\\s*'([^']*)'`))?.[1] ?? null;

/** `var NAME = [['a', 'b'], ...];` */
const pairs = (name: string): string[][] | null => {
    const body = script.match(new RegExp(`var\\s+${name}\\s*=\\s*\\[([\\s\\S]*?)\\];`))?.[1];
    if (body === undefined) return null;
    return [...body.matchAll(/\[\s*'([^']*)'\s*,\s*'([^']*)'\s*\]/g)].map((m) => [m[1], m[2]]);
};

/** `var NAME = ['a', 'b'];` */
const list = (name: string): string[] | null => {
    const body = script.match(new RegExp(`var\\s+${name}\\s*=\\s*\\[([^\\]]*)\\];`))?.[1];
    if (body === undefined) return null;
    return [...body.matchAll(/'([^']*)'/g)].map((m) => m[1]);
};

describe('pre-paint theme bootstrap', () => {
    it('lists the same themes, in the same order, as theme.ts', () => {
        expect(pairs('THEMES')).toEqual(THEMES.map((theme) => [theme.id, theme.scheme]));
    });

    it('asks the OS about dark before light, as systemTheme does', () => {
        // Order decides which theme a device that somehow answers both gets,
        // and it is the one thing a reader of either file cannot infer.
        expect(list('SCHEMES')).toEqual(['dark', 'light']);
    });

    it('reads the preference from the same storage key', () => {
        expect(literal('STORAGE_KEY')).toBe(THEME_STORAGE_KEY);
    });

    it('falls back to the same theme on silence', () => {
        expect(literal('DEFAULT_THEME')).toBe(DEFAULT_THEME);
    });

    it('stamps the attribute the token blocks key off', () => {
        expect(script).toMatch(/document\.documentElement\.dataset\.theme\s*=/);
    });
});
