import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { CHAT_TOOLS } from '@sskrc/chat-types/chatTools';
import { resources as kit } from '@sskrc/ui-kit/locales';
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

    // "What it can do" tells of a tool by `chat.capabilities.tools.<name>`, a key
    // made from the name, so the check of `t()` calls above cannot see a tool
    // added to the table. `tool_search` is the model's, never told of.
    it('have a sentence in "what it can do" for every tool of the chat but tool_search', () => {
        const missing = Object.keys(CHAT_TOOLS).filter((tool) => tool !== 'tool_search').flatMap((tool) =>
            (['en', 'ja'] as const).filter((language) => !has(resources[language], `chat.capabilities.tools.${tool}`)).map((language) => `${tool} (${language})`),
        );
        expect(missing).toEqual([]);
    });

    // The chat is for any app, so its words name no other app's tool or place
    // (chat-product-split-2026-11-07.md G1). The words an app has for its own
    // are the app's: `ChatHost.words` and the labels of `ChatHost.tools`.
    it('say nothing of the file server a chat was first made for', () => {
        const FOREIGN = /\bRAG\b|rag-system|フォルダ|folder|ストレージ|エクスプローラ|explorer|インデックス|\bindex(ed)?\b|写真メタデータ/i;
        const found = (['en', 'ja'] as const).flatMap((language) => {
            const flat = (tree: unknown, prefix = ''): Array<[string, string]> =>
                typeof tree === 'string'
                    ? [[prefix, tree]]
                    : Object.entries(tree as Record<string, unknown>).flatMap(([key, child]) => flat(child, prefix ? `${prefix}.${key}` : key));
            return flat(resources[language]).filter(([, words]) => FOREIGN.test(words)).map(([key, words]) => `${language} ${key}: ${words}`);
        });
        expect(found).toEqual([]);
    });
});
