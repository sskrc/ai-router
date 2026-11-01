import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { resources } from '../index';

/**
 * The kit's bundle answers every key the kit asks for, in both languages, so
 * an app that adds only this bundle to i18next shows no raw key in the kit's
 * components. (The app's own test reads the kit's sources against the app's
 * catalog and the bundle together; this one reads them against the bundle
 * alone.)
 */

const SRC = fileURLToPath(new URL('../..', import.meta.url));

const sources = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        const path = join(dir, entry.name);
        if (entry.isDirectory()) return entry.name === '__tests__' || entry.name === 'locales' ? [] : sources(path);
        return /\.tsx?$/.test(entry.name) ? [path] : [];
    });

/** A key the kit names: `t('a.b')` and the `titleKey`/`labelKey` of the shortcut registry. */
const KEY = /(?:\bt\(\s*|(?:titleKey|labelKey):\s*)(['"])([A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z0-9_-]+)+)\1/g;

const has = (tree: unknown, key: string): boolean => {
    let node = tree as Record<string, unknown> | string | undefined;
    for (const part of key.split('.')) {
        if (node === undefined || typeof node === 'string') return false;
        node = node[part] as Record<string, unknown> | string | undefined;
    }
    return node !== undefined;
};

const leaves = (tree: unknown, prefix = ''): string[] =>
    typeof tree === 'string'
        ? [prefix]
        : Object.entries(tree as Record<string, unknown>).flatMap(([key, child]) => leaves(child, prefix ? `${prefix}.${key}` : key));

describe('the kit translations', () => {
    const asked = sources(SRC).flatMap((path) => [...readFileSync(path, 'utf8').matchAll(KEY)].map((match) => match[2]));

    it('read the keys the components ask for', () => {
        expect(asked.length).toBeGreaterThan(40);
    });

    it('define each of them in both languages', () => {
        const missing = [...new Set(asked)].flatMap((key) => (['en', 'ja'] as const).filter((language) => !has(resources[language], key)).map((language) => `${key} (${language})`));
        expect(missing).toEqual([]);
    });

    it('have the same keys in both languages', () => {
        expect(leaves(resources.en).sort()).toEqual(leaves(resources.ja).sort());
    });
});
