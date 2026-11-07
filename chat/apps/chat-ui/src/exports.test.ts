import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';

/**
 * The package's public face is the `exports` table of package.json, and only
 * that: an app imports `@rag-system/chat-ui/AIChat`, not a path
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

/** The source files a file imports, `import()` included (relative specifiers only: the other packages of the repository are read through their own tables, `packageBoundary.test.ts`). */
const importsOf = (file: string): string[] => {
    const source = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
    const found: string[] = [];
    const reach = (specifier: string) => {
        if (!specifier.startsWith('.')) return;
        const base = resolve(dirname(file), specifier);
        const reached = [base, `${base}.ts`, `${base}.tsx`, join(base, 'index.ts'), join(base, 'index.tsx')].find((path) => /\.tsx?$/.test(path) && existsSync(path));
        if (reached) found.push(reached);
    };
    const visit = (node: ts.Node) => {
        if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier && ts.isStringLiteralLike(node.moduleSpecifier)) reach(node.moduleSpecifier.text);
        // The chat loads some of its dialogs when they are first drawn.
        else if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword && ts.isStringLiteralLike(node.arguments[0])) reach(node.arguments[0].text);
        ts.forEachChild(node, visit);
    };
    visit(source);
    return found;
};

describe('the exports table', () => {
    const targets = Object.entries(exportsTable).map(([key, target]) => ({ key, path: join(ROOT, target) }));
    // What a build writes (`pnpm build:bundle`: the one-file build for a page with no bundler). The row is the file's name; the file is there once it is built.
    const built = targets.filter(({ path }) => relative(ROOT, path).startsWith('dist/'));
    // The source the one-file build is made from: a way in that is not a row.
    const BUNDLE_ENTRY = join(SRC, 'bundle.ts');

    it('names only files that exist (the build\'s excepted), and no test', () => {
        expect(targets.filter(({ path }) => !built.some((one) => one.path === path) && !existsSync(path)).map(({ key }) => key)).toEqual([]);
        expect(built.map(({ key }) => key)).toEqual(['./bundle', './bundle.css']);
        expect(existsSync(BUNDLE_ENTRY)).toBe(true);
        expect(targets.filter(({ path }) => isTest(relative(ROOT, path))).map(({ key }) => key)).toEqual([]);
    });

    it('is a way in to every source file', () => {
        const reached = new Set<string>();
        const queue = [...targets.map(({ path }) => path).filter((path) => /\.tsx?$/.test(path)), BUNDLE_ENTRY];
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
