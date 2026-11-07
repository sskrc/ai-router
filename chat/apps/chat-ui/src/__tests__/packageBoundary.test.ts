import { readFileSync } from 'node:fs';
import { builtinModules } from 'node:module';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { chainTo, closureOf, packageSources, readFromDisk, requestsMadeIn, specifiersOf, walk, workspaceFile, type ReadSource } from './sourceGraph';

/**
 * What the chat reaches, and what it carries with it (ai-router-2026-11-01.md
 * F6c; before the chat was a package, F1 and F6a kept it from the app by two
 * tests of the app).
 *
 * The chat reaches the app around it only through its `ChatHost`
 * (`chatHost.ts`) and the server behind it only through its `ChatTransport`
 * (`chatTransport.ts`). It is a package of its own, so the rule is the
 * package's, and it is held three ways:
 *
 *   1. What `package.json` says: the only packages of ours (`@sskrc/`) it
 *      depends on are the kit (a repository of its own, installed from its
 *      Release) and the chat's types, and no package that makes a request. The
 *      direction is one way: the app depends on the chat, the chat does not
 *      know the app.
 *   2. What every file imports: a path inside `src/`, a package it declares
 *      (the kit and the chat's types through their `exports` tables), or a Node
 *      built-in in a test. A relative path that leaves `src/` is how a chat
 *      file would read the app's own source, which the old tests listed place
 *      by place (the explorer, the router, the contexts, `lib/api`).
 *   3. What it carries: the files it reaches through those imports, the kit's
 *      and the chat's types' included, make no request and name no package that
 *      makes one. How the chat asks a server is the transport's, and what a
 *      shared piece (Markdown, the speech player) needs of the app is handed
 *      in (`PlantUmlServerContext`, `SpeechSource`).
 *
 * Tests are held to it too: they give the chat a host (`fakeChatHost`) and a
 * transport (`fakeChatTransport`), not a mock of a module behind it.
 *
 * Imports are read with the TypeScript parser, so a path in a comment or a
 * string is not one; `import()` and the `vi.mock`/`vi.importActual` family are
 * read as imports (`sourceGraph.ts`).
 */

const packageDir = fileURLToPath(new URL('../..', import.meta.url));
const srcDir = join(packageDir, 'src');
const appsDir = resolve(packageDir, '..');
const manifest = JSON.parse(readFileSync(join(packageDir, 'package.json'), 'utf8')) as {
    dependencies: Record<string, string>;
    peerDependencies: Record<string, string>;
    devDependencies: Record<string, string>;
};

/** The packages of ours (`@sskrc/`) the chat may depend on. */
const REPOSITORY_PACKAGES = ['@sskrc/chat-types', '@sskrc/ui-kit'];

/** Packages that make a request: the transport makes them for the chat. */
const REQUEST_PACKAGES = ['axios'];

/** Where the chat may carry files from: its own source, the kit's (where it is installed) and the chat's types'. */
const CARRIED = [srcDir + sep, ...packageSources];

const isTest = (path: string) => /(^|\/)__tests__\//.test(path) || /\.test\.tsx?$/.test(path);
const declared = (): Set<string> => new Set([...Object.keys(manifest.dependencies), ...Object.keys(manifest.peerDependencies), ...Object.keys(manifest.devDependencies)]);

/** `react-dom/client` is the package `react-dom`; `@sskrc/ui-kit/hooks/x` is `@sskrc/ui-kit`. */
const packageOf = (specifier: string): string => {
    const parts = specifier.split('/');
    return specifier.startsWith('@') ? parts.slice(0, 2).join('/') : parts[0];
};

/**
 * What a file imports that the chat may not: a path that leaves `src/`, a
 * package it does not declare, a package of this repository the table does not
 * name, and a way into a package past its `exports` table.
 */
const strayImports = (file: string, specifiers: string[], names: Set<string>): string[] => {
    const stray: string[] = [];
    for (const specifier of specifiers) {
        if (specifier.startsWith('.')) {
            const target = resolve(dirname(file), specifier);
            if (target !== srcDir && !target.startsWith(srcDir + sep)) stray.push(`imports ${specifier}, which is outside src/`);
        } else if (specifier.startsWith('node:') || builtinModules.includes(specifier)) {
            if (!isTest(relative(srcDir, file))) stray.push(`imports ${specifier}, a Node built-in, in a file that ships`);
        } else if (!names.has(packageOf(specifier))) {
            stray.push(`imports ${specifier}, which package.json does not declare`);
        } else if (packageOf(specifier).startsWith('@sskrc/')) {
            if (!REPOSITORY_PACKAGES.includes(packageOf(specifier))) stray.push(`imports ${specifier}, a package of the repository the chat does not use`);
            else if (workspaceFile(specifier) === undefined) stray.push(`imports ${specifier}, which the package's exports table does not have`);
        }
    }
    return stray;
};

/** What the closure reaches that it may not: a file outside the three sources, a request, a package that makes one. */
const leaksOf = (roots: string[], read: ReadSource, resolveBare?: (specifier: string) => string | undefined, carried: string[] = CARRIED): string[] => {
    const closure = closureOf(roots, read, undefined, resolveBare);
    const leaks: string[] = [];
    for (const file of closure.files.keys()) {
        if (!carried.some((dir) => file.startsWith(dir))) leaks.push(`reaches ${relative(appsDir, file)}: ${chainTo(closure, file, appsDir)}`);
        for (const request of requestsMadeIn(read(file) ?? '')) leaks.push(`${relative(appsDir, file)} calls ${request}`);
    }
    for (const name of REQUEST_PACKAGES) {
        for (const file of closure.packages.get(name) ?? []) leaks.push(`reaches ${name}: ${chainTo(closure, file, appsDir)}`);
    }
    return leaks;
};

describe('the chat is a package that does not know the app', () => {
    it('depends on the kit and the chat\'s types and on no package that makes requests', () => {
        const repository = Object.keys({ ...manifest.dependencies, ...manifest.peerDependencies, ...manifest.devDependencies }).filter((name) => name.startsWith('@sskrc/'));
        expect(repository.sort()).toEqual(REPOSITORY_PACKAGES);
        expect(Object.keys(manifest.dependencies)).toEqual(expect.arrayContaining(REPOSITORY_PACKAGES));
        expect([...declared()].filter((name) => REQUEST_PACKAGES.includes(name) || name === 'web_ui')).toEqual([]);
    });

    it('imports a path inside src/ or a package it declares, in every file and every test', () => {
        const files = walk(srcDir);
        expect(files.length).toBeGreaterThan(100);
        const names = declared();
        const stray = files.flatMap((file) => strayImports(file, specifiersOf(file), names).map((what) => `${relative(srcDir, file)} ${what}`));
        expect(stray).toEqual([]);
    });

    it('makes no request of its own', () => {
        const files = walk(srcDir);
        const made = files.flatMap((file) => requestsMadeIn(readFileSync(file, 'utf8')).map((request) => `${relative(srcDir, file)} calls ${request}`));
        expect(made).toEqual([]);
    });

    it('carries only its own files, the kit and the chat\'s types, and none of them makes a request', () => {
        const roots = walk(srcDir).filter((file) => !isTest(relative(srcDir, file)));
        expect(roots.length).toBeGreaterThan(50);
        // The kit's and the chat's types' files are followed through those packages' exports, and they may leak no more than the chat's own.
        expect(leaksOf(roots, readFromDisk, workspaceFile)).toEqual([]);
    });

    describe('sees a stray import', () => {
        const file = join(srcDir, 'Thing.tsx');
        const names = new Set(['react', 'framer-motion', '@sskrc/ui-kit', '@sskrc/chat-types', 'vitest']);
        const strays = (...specifiers: string[]) => strayImports(file, specifiers, names);

        it('lets a path inside src/, a declared package and the kit through', () => {
            expect(strays('./chatHost', './sub/../chatHost', 'react', 'react/jsx-runtime', 'framer-motion', '@sskrc/ui-kit/components/SelectMenu', '@sskrc/chat-types/turn')).toEqual([]);
        });

        it('sees the app\'s source read by a path', () => {
            expect(strays('../../frontend-web/src/lib/api')).toEqual(['imports ../../frontend-web/src/lib/api, which is outside src/']);
            expect(strays('../../../frontend-web/src/components/FileExplorer/FullPreviewOverlay')).toHaveLength(1);
            expect(strays('../..')).toHaveLength(1);
        });

        it('sees a package that is not declared, and the app named like a package', () => {
            expect(strays('axios')).toEqual(['imports axios, which package.json does not declare']);
            expect(strays('web_ui/src/lib/api')).toHaveLength(1);
            expect(strays('@rag-web/types')).toHaveLength(1);
        });

        it('sees a package of the repository the chat does not use, and a way past the exports table', () => {
            const more = new Set([...names, '@sskrc/chat-ui', '@sskrc/other']);
            expect(strayImports(file, ['@sskrc/other/x'], more)).toEqual(['imports @sskrc/other/x, a package of the repository the chat does not use']);
            expect(strayImports(file, ['@sskrc/ui-kit/styles/tokens.css', '@sskrc/ui-kit/src/utils/ime'], names)).toEqual([
                "imports @sskrc/ui-kit/styles/tokens.css, which the package's exports table does not have",
                "imports @sskrc/ui-kit/src/utils/ime, which the package's exports table does not have",
            ]);
        });

        it('keeps a Node built-in to the tests', () => {
            expect(strays('node:fs')).toEqual(['imports node:fs, a Node built-in, in a file that ships']);
            expect(strayImports(join(srcDir, '__tests__', 'a.test.ts'), ['node:fs', 'fs'], names)).toEqual([]);
        });
    });

    describe('sees a leak', () => {
        // A tiny repository: the roots are chat files, and the rest stand where the apps' files stand,
        // the kit's and the chat's types' sources among them.
        const at = (path: string) => join(appsDir, path);
        const carried = ['chat-ui', 'ui-kit', 'chat-types'].map((name) => join(appsDir, name, 'src') + sep);
        const repo = (files: Record<string, string>): ReadSource => (path) => files[relative(appsDir, path).split(sep).join('/')];
        const roots = [at('chat-ui/src/Thing.tsx')];

        it('passes a closure of the chat\'s own files and the kit\'s', () => {
            const read = repo({
                'chat-ui/src/Thing.tsx': "import { a } from './useA'; import { b } from '@sskrc/ui-kit/utils/b';",
                'chat-ui/src/useA.ts': "import React from 'react'; export const a = 1;",
                'ui-kit/src/utils/b.ts': 'export const b = 1;',
            });
            const bare = (specifier: string) => (specifier === '@sskrc/ui-kit/utils/b' ? at('ui-kit/src/utils/b.ts') : undefined);
            expect(leaksOf(roots, read, bare, carried)).toEqual([]);
        });

        it('names the chain to a file of the app that is two steps away', () => {
            const read = repo({
                'chat-ui/src/Thing.tsx': "import { a } from './useA';",
                'chat-ui/src/useA.ts': "import { api } from '../../frontend-web/src/lib/api';",
                'frontend-web/src/lib/api/index.ts': "import axios from 'axios';",
            });
            expect(leaksOf(roots, read, undefined, carried)).toEqual([
                'reaches frontend-web/src/lib/api/index.ts: frontend-web/src/lib/api/index.ts <- chat-ui/src/useA.ts <- chat-ui/src/Thing.tsx',
                'reaches axios: frontend-web/src/lib/api/index.ts <- chat-ui/src/useA.ts <- chat-ui/src/Thing.tsx',
            ]);
        });

        it('sees a file of the app reached by a type-only import, a re-export and import()', () => {
            for (const line of [
                "import type { UserJob } from '../../frontend-web/src/services/UserJobService';",
                "export { isActiveState } from '../../frontend-web/src/services/UserJobService';",
                "const later = () => import('../../frontend-web/src/services/UserJobService');",
            ]) {
                const read = repo({ 'chat-ui/src/Thing.tsx': line, 'frontend-web/src/services/UserJobService.ts': '' });
                expect(leaksOf(roots, read, undefined, carried), line).toEqual([
                    'reaches frontend-web/src/services/UserJobService.ts: frontend-web/src/services/UserJobService.ts <- chat-ui/src/Thing.tsx',
                ]);
            }
        });

        it('sees a request made in a shared piece, and axios named there', () => {
            const read = repo({
                'chat-ui/src/Thing.tsx': "import { load } from '@sskrc/ui-kit/utils/load';",
                'ui-kit/src/utils/load.ts': "import axios from 'axios'; export const load = () => fetch('/x');",
            });
            const bare = (specifier: string) => (specifier === '@sskrc/ui-kit/utils/load' ? at('ui-kit/src/utils/load.ts') : undefined);
            expect(leaksOf(roots, read, bare, carried)).toEqual([
                'ui-kit/src/utils/load.ts calls fetch',
                'reaches axios: ui-kit/src/utils/load.ts <- chat-ui/src/Thing.tsx',
            ]);
        });

        it('does not take a folder for a name that only starts like it', () => {
            const read = repo({
                'chat-ui/src/Thing.tsx': "import { a } from '../../ui-kit-like/src/a';",
                'ui-kit-like/src/a.ts': '',
            });
            expect(leaksOf(roots, read, undefined, carried)).toEqual(['reaches ui-kit-like/src/a.ts: ui-kit-like/src/a.ts <- chat-ui/src/Thing.tsx']);
        });
    });

    it('sees a request made without the transport', () => {
        expect(requestsMadeIn('const r = await fetch(url); const s = new EventSource(u);')).toEqual(['fetch', 'EventSource']);
        expect(requestsMadeIn('window.fetch(url); globalThis.fetch(url); new window.XMLHttpRequest();')).toEqual(['fetch', 'fetch', 'XMLHttpRequest']);
        expect(requestsMadeIn('navigator.sendBeacon(u); transport.fetchStatus(); prefetch(x);')).toEqual(['navigator.sendBeacon']);
        expect(requestsMadeIn('// fetch(url)\nconst s = "new EventSource()";')).toEqual([]);
    });
});
