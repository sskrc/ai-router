import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';

/**
 * The package's public face is the `exports` table of package.json, and only
 * that: an app imports `@rag-system/ui-kit/components/SelectMenu`, not a path
 * into `src/`. The table is held to the files in both directions: every row
 * names a source file (not a test), and every source file is either a row or
 * reached from one, so a module nobody can import cannot sit here unnoticed.
 */

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const SRC = join(ROOT, 'src');
const exportsTable = (JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')) as { exports: Record<string, string> }).exports;

const isTest = (path: string) => /(^|\/)__tests__\//.test(path) || /\.(test|spec)\.tsx?$/.test(path);

const walk = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        const path = join(dir, entry.name);
        return entry.isDirectory() ? walk(path) : [path];
    });

/** The source files a file imports (relative specifiers only: the kit imports no other package of the repository). */
const importsOf = (file: string): string[] => {
    const source = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
    const found: string[] = [];
    const visit = (node: ts.Node) => {
        if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier && ts.isStringLiteralLike(node.moduleSpecifier) && node.moduleSpecifier.text.startsWith('.')) {
            const base = resolve(dirname(file), node.moduleSpecifier.text);
            const reached = [base, `${base}.ts`, `${base}.tsx`, join(base, 'index.ts'), join(base, 'index.tsx')].find((path) => /\.tsx?$/.test(path) && existsSync(path));
            if (reached) found.push(reached);
        }
        ts.forEachChild(node, visit);
    };
    visit(source);
    return found;
};

describe('the exports table', () => {
    const targets = Object.entries(exportsTable).map(([key, target]) => ({ key, path: join(ROOT, target) }));

    it('names only files that exist, and no test', () => {
        expect(targets.filter(({ path }) => !existsSync(path)).map(({ key }) => key)).toEqual([]);
        expect(targets.filter(({ path }) => isTest(relative(ROOT, path))).map(({ key }) => key)).toEqual([]);
    });

    it('is a way in to every source file', () => {
        const reached = new Set<string>();
        const queue = targets.map(({ path }) => path).filter((path) => /\.tsx?$/.test(path));
        for (let file = queue.pop(); file !== undefined; file = queue.pop()) {
            if (reached.has(file)) continue;
            reached.add(file);
            queue.push(...importsOf(file));
        }
        const orphans = walk(SRC)
            .filter((path) => /\.tsx?$/.test(path) && !/\.d\.ts$/.test(path) && !isTest(relative(ROOT, path)))
            .filter((path) => !reached.has(path))
            .map((path) => relative(SRC, path));
        expect(orphans).toEqual([]);
    });
});
