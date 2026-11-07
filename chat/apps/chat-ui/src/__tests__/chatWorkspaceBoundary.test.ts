import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { specifiersOfText } from './sourceGraph';

/**
 * What `chat/`, the tree of the chat's repository (D1 of
 * chat-product-split-2026-11-07.md), reads of AI-Router's tree, on the screen's
 * side. The Rust side is `guards.rs` of `ai-harness`; the two hold the same rule:
 * `chat/` reads `ai-contract`, `ai-router-client`, `llm-wire` and the kit
 * (`@sskrc/ui-kit`), and what it reads besides is listed here with the step that
 * ends it.
 *
 * `chat-ui`'s own `packageBoundary.test.ts` holds what chat-ui imports. This
 * holds all three packages of the workspace (chat-ui, the SDK and the example),
 * their manifests and the workspace's `pnpm.overrides`, and every relative import
 * of the files outside `src/` (the example's check, the examples' pages).
 */

const chatDir = fileURLToPath(new URL('../../../..', import.meta.url));
const appsDir = join(chatDir, 'apps');
const aiRouterDir = dirname(chatDir);

/** The packages of the workspace: a package missing is a finding, not a package skipped. */
const PACKAGES = ['chat-ui', 'chat-sdk-ts', 'example-minimal-chat'];

/** The packages of ours (`@sskrc/`) the chat may depend on, and what ends each that is not for good. */
const REPOSITORY_PACKAGES: Record<string, string | undefined> = {
    '@sskrc/ui-kit': undefined,
    '@sskrc/ai-router-types': 'P1 (the chat\'s types are `chat/apps/chat-types`, and what it reads of AI-Router\'s is a tarball of its Release)',
};

/**
 * What a `file:` or `link:` of the workspace's `pnpm.overrides` may point at, outside `chat/`, as a
 * path from the root of AI-Router's tree: the kit's tarball (`vendor/ui-kit/…`) and the AI types.
 */
const OVERRIDE_TARGETS: [RegExp, string | undefined][] = [
    [/^vendor\/ui-kit\/sskrc-ui-kit-\d+\.\d+\.\d+\.tgz$/, undefined],
    [/^apps\/ai-types$/, 'P1'],
];

/** The files outside `chat/` that a source of the workspace imports, by relative path from AI-Router's root, with the step that ends each. */
const ALLOWED_FILES: [string, string][] = [
    ['apps/e2e-kit/chrome.mjs', 'P4 (copied to `chat/apps/e2e-kit`)'],
];

const readJson = <T>(path: string): T => JSON.parse(readFileSync(path, 'utf8')) as T;

interface Manifest {
    name: string;
    dependencies?: Record<string, string>;
    devDependencies?: Record<string, string>;
    peerDependencies?: Record<string, string>;
}

const manifests = (): Record<string, Manifest> =>
    Object.fromEntries(PACKAGES.map((name) => [name, readJson<Manifest>(join(appsDir, name, 'package.json'))]));

const sourcesOf = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        if (['node_modules', 'dist', 'out', 'data'].includes(entry.name)) return [];
        const path = join(dir, entry.name);
        if (entry.isDirectory()) return sourcesOf(path);
        return /\.(m?[jt]sx?)$/.test(entry.name) ? [path] : [];
    });

describe('chat/ reads of AI-Router\'s tree only what it is allowed to', () => {
    it('has its own workspace, with the three packages', () => {
        expect(existsSync(join(chatDir, 'pnpm-workspace.yaml'))).toBe(true);
        expect(existsSync(join(chatDir, 'pnpm-lock.yaml'))).toBe(true);
        expect(readFileSync(join(chatDir, 'pnpm-workspace.yaml'), 'utf8')).toMatch(/packages:\s*\n\s*-\s*apps\/\*/);
        for (const name of PACKAGES) expect(existsSync(join(appsDir, name, 'package.json')), `${name} is a package of the chat's workspace`).toBe(true);
    });

    it('depends on no package of ours but the kit and the AI types, and on the workspace\'s own by `workspace:`', () => {
        const all = manifests();
        const own = new Set(Object.values(all).map((manifest) => manifest.name));
        const found: string[] = [];
        for (const [dir, manifest] of Object.entries(all)) {
            for (const section of ['dependencies', 'devDependencies', 'peerDependencies'] as const) {
                for (const [name, spec] of Object.entries(manifest[section] ?? {})) {
                    if (name.startsWith('@sskrc/') && !(name in REPOSITORY_PACKAGES)) found.push(`${dir} ${section} ${name}: a package of ours the chat does not use`);
                    if (/^(file|link|portal):/.test(spec)) found.push(`${dir} ${section} ${name}: ${spec} (a path is the workspace's overrides, not a package's)`);
                    if (spec.startsWith('workspace:') && !own.has(name)) found.push(`${dir} ${section} ${name}: ${spec}, which is not a package of the chat's workspace`);
                }
            }
        }
        expect(found).toEqual([]);
        // The kit and the AI types are what chat-ui is made of: the two have to stay named.
        expect(Object.keys(all['chat-ui'].dependencies ?? {})).toEqual(expect.arrayContaining(Object.keys(REPOSITORY_PACKAGES)));
    });

    it('points `pnpm.overrides` outside chat/ only at the kit\'s tarball and the AI types', () => {
        const top = readJson<{ pnpm?: { overrides?: Record<string, string> } }>(join(chatDir, 'package.json'));
        const overrides = top.pnpm?.overrides ?? {};
        const found: string[] = [];
        const used = new Set<string>();
        for (const [name, spec] of Object.entries(overrides)) {
            const match = /^(file|link):(.+)$/.exec(spec);
            if (!match) continue;
            const target = relative(aiRouterDir, resolve(chatDir, match[2])).split(sep).join('/');
            if (!target.startsWith('..') && !target.startsWith('chat/')) {
                const allowed = OVERRIDE_TARGETS.find(([pattern]) => pattern.test(target));
                if (allowed) used.add(String(allowed[0]));
                else found.push(`${name}: ${spec} reaches ${target} of AI-Router's tree`);
                if (allowed) expect(existsSync(resolve(chatDir, match[2])), `${name}: ${spec} is not there`).toBe(true);
            } else if (target.startsWith('..')) {
                found.push(`${name}: ${spec} leaves AI-Router's tree`);
            }
        }
        expect(found).toEqual([]);
        // Both are used: the workspace reads the kit's tarball and the AI types.
        expect([...used].length).toBe(OVERRIDE_TARGETS.length);
        expect(Object.keys(overrides)).toEqual(expect.arrayContaining(Object.keys(REPOSITORY_PACKAGES)));
    });

    it('imports by a relative path only inside its package, but the files listed with the step that ends each', () => {
        const found: string[] = [];
        const used = new Set<string>();
        let read = 0;
        for (const name of PACKAGES) {
            const packageDir = join(appsDir, name);
            for (const file of sourcesOf(packageDir)) {
                read += 1;
                for (const specifier of specifiersOfText(file, readFileSync(file, 'utf8'))) {
                    if (!specifier.startsWith('.')) continue;
                    const target = resolve(dirname(file), specifier);
                    if (target === packageDir || target.startsWith(packageDir + sep)) continue;
                    const fromAiRouter = relative(aiRouterDir, target).split(sep).join('/');
                    const allowed = ALLOWED_FILES.find(([path]) => path === fromAiRouter);
                    if (allowed) used.add(allowed[0]);
                    else found.push(`${relative(chatDir, file)} imports ${specifier}, which is outside its package`);
                    if (allowed) expect(existsSync(target), `${relative(chatDir, file)} imports ${specifier}, which is not there`).toBe(true);
                }
            }
        }
        expect(read).toBeGreaterThan(100);
        expect(found).toEqual([]);
        // An allowance that nothing uses is the step's to take away.
        expect(ALLOWED_FILES.map(([path]) => path).filter((path) => !used.has(path))).toEqual([]);
    });
});
