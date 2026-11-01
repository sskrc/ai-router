import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { resources as kit } from '@rag-system/ui-kit/locales';
import { resources } from '../index';

/**
 * The chat's bundle and the kit's answer every key the chat asks for, in both
 * languages, so an app that adds those two bundles to i18next shows no raw key
 * in the chat. (The app's own test reads the same sources against its catalog
 * and the bundles together.) A key the chat asks for with a name built at run
 * time (`chat.tools.${tool}`) is not read here: its whole tree is the chat's.
 */

const SRC = fileURLToPath(new URL('../..', import.meta.url));

const sources = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        const path = join(dir, entry.name);
        if (entry.isDirectory()) return entry.name === '__tests__' || entry.name === 'locales' || entry.name === 'testing' ? [] : sources(path);
        return /\.tsx?$/.test(entry.name) ? [path] : [];
    });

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

describe('the chat translations', () => {
    const asked = sources(SRC).flatMap((path) => [...readFileSync(path, 'utf8').matchAll(KEY)].map((match) => match[2]));

    it('read the keys the components ask for', () => {
        expect(asked.length).toBeGreaterThan(150);
    });

    it('define each of them in both languages, in the chat bundle or the kit', () => {
        const missing = [...new Set(asked)].flatMap((key) =>
            (['en', 'ja'] as const).filter((language) => !has(resources[language], key) && !has(kit[language], key)).map((language) => `${key} (${language})`),
        );
        expect(missing).toEqual([]);
    });

    it('repeat nothing the kit says', () => {
        const kitKeys = new Set(leaves(kit.en));
        expect(leaves(resources.en).filter((key) => kitKeys.has(key))).toEqual([]);
    });

    it('have the same keys in both languages', () => {
        expect(leaves(resources.en).sort()).toEqual(leaves(resources.ja).sort());
    });
});
