import { readdirSync, readFileSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

/**
 * Reading the source of the chat as a graph: which modules a file names, which
 * requests it makes, and which files a set of roots reaches through relative
 * imports. Used by `packageBoundary.test.ts`. Imports are read with the
 * TypeScript parser, so a path in a comment or a string is not one.
 *
 * The reading of what a source imports (`specifiersOfText`) is also kept by
 * RAG-System's web app (`src/__tests__/sourceImports.ts`, a copy in another
 * repository); `sourceGraphCopy.test.ts` holds this one to the cases that the
 * web app's `sourceImportsCopy.test.ts` holds that one to.
 *
 * Not a test file: the tests import it.
 */

const MODULE_CALLEES = new Set(['import', 'require', 'vi.mock', 'vi.doMock', 'vi.importActual', 'vi.importMock']);

/** Globals that make a request. */
const REQUEST_GLOBALS = new Set(['fetch', 'XMLHttpRequest', 'EventSource', 'WebSocket', 'navigator.sendBeacon']);

export const walk = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        const path = join(dir, entry.name);
        if (entry.isDirectory()) return walk(path);
        return /\.tsx?$/.test(entry.name) ? [path] : [];
    });

/** Every module a text names: static imports, `export … from`, `import()`, `require()`, `import type` and `vi.mock()`. */
export const specifiersOfText = (file: string, text: string): string[] => {
    const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
    const found: string[] = [];
    const visit = (node: ts.Node) => {
        if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier && ts.isStringLiteralLike(node.moduleSpecifier)) {
            found.push(node.moduleSpecifier.text);
        } else if (ts.isCallExpression(node) && node.arguments.length > 0 && ts.isStringLiteralLike(node.arguments[0])) {
            const callee = node.expression.kind === ts.SyntaxKind.ImportKeyword ? 'import' : node.expression.getText(source);
            if (MODULE_CALLEES.has(callee)) found.push(node.arguments[0].text);
        } else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument) && ts.isStringLiteral(node.argument.literal)) {
            found.push(node.argument.literal.text);
        }
        ts.forEachChild(node, visit);
    };
    visit(source);
    return found;
};

export const specifiersOf = (file: string): string[] => specifiersOfText(file, readFileSync(file, 'utf8'));

/** The request-making globals a text calls or constructs (`fetch(…)`, `new EventSource(…)`). */
export const requestsMadeIn = (text: string): string[] => {
    const source = ts.createSourceFile('source.ts', text, ts.ScriptTarget.Latest, true);
    const found: string[] = [];
    const visit = (node: ts.Node) => {
        if (ts.isCallExpression(node) || ts.isNewExpression(node)) {
            const callee = node.expression.getText(source).replace(/^(window|globalThis)\./, '');
            if (REQUEST_GLOBALS.has(callee)) found.push(callee);
        }
        ts.forEachChild(node, visit);
    };
    visit(source);
    return found;
};

/** What the graph is read from: the text of a file, or undefined where there is none. */
export type ReadSource = (path: string) => string | undefined;

export const readFromDisk: ReadSource = (path) => {
    try {
        return statSync(path).isFile() ? readFileSync(path, 'utf8') : undefined;
    } catch {
        return undefined;
    }
};

/** The source file a relative specifier from `file` names (`./a` is `a.ts`, `a.tsx` or `a/index.ts(x)`), if there is one. */
const resolveRelative = (file: string, specifier: string, read: ReadSource): string | undefined => {
    const base = resolve(dirname(file), specifier);
    return [base, `${base}.ts`, `${base}.tsx`, join(base, 'index.ts'), join(base, 'index.tsx')].find((path) => /\.tsx?$/.test(path) && read(path) !== undefined);
};

export interface Closure {
    /** Every source file reached, the roots included, each with the file that first led to it (roots have none). */
    files: Map<string, string | undefined>;
    /** Every package named (`react`, `axios`), each with the files that name it. */
    packages: Map<string, string[]>;
}

/**
 * Everything the roots reach through imports of source files, type-only imports
 * and `import()` included: a package made of the roots has to carry all of it.
 * A relative specifier that is not a `.ts`/`.tsx` file (a stylesheet, an
 * asset) leads nowhere.
 */
export const closureOf = (
    roots: string[],
    read: ReadSource = readFromDisk,
    specifiers: (file: string, text: string) => string[] = specifiersOfText,
    /** The file a package specifier names, for a package of this repository whose source is part of what is carried (the kit, the AI types). */
    resolveBare: (specifier: string) => string | undefined = () => undefined,
): Closure => {
    const files = new Map<string, string | undefined>(roots.map((root) => [root, undefined]));
    const packages = new Map<string, string[]>();
    const queue = [...roots];
    for (let file = queue.pop(); file !== undefined; file = queue.pop()) {
        for (const specifier of specifiers(file, read(file) ?? '')) {
            const own = specifier.startsWith('.') ? undefined : resolveBare(specifier);
            if (!specifier.startsWith('.') && own === undefined) {
                packages.set(specifier, [...(packages.get(specifier) ?? []), file]);
                continue;
            }
            const reached = own !== undefined && read(own) !== undefined ? own : resolveRelative(file, specifier, read);
            if (reached && !files.has(reached)) {
                files.set(reached, file);
                queue.push(reached);
            }
        }
    }
    return { files, packages };
};

/** `a <- b <- c`: how the roots lead to `file`, for a message that says where to cut. */
export const chainTo = (closure: Closure, file: string, srcDir: string): string => {
    const chain: string[] = [];
    for (let at: string | undefined = file; at !== undefined; at = closure.files.get(at)) chain.push(relative(srcDir, at).split(sep).join('/'));
    return chain.join(' <- ');
};

/**
 * The source of the packages the chat uses (the kit, the AI types) by the
 * specifier an app writes (`@sskrc/ui-kit/components/SelectMenu`,
 * `@sskrc/ai-router-types/chatTools`), through each package's own `exports`
 * table: what a package of the chat carries is those files, and they have to
 * stay as free of requests as the chat's own. The kit is a repository of its
 * own and comes installed from its Release's tarball (ai-router-rag-remnants-rn9-2026-11-07.md):
 * its source is where this package resolves it, through its `./package.json`
 * row. The AI types are AI-Router's `apps/ai-types`, which this workspace links
 * (`pnpm.overrides` of `chat/package.json`) until P1 of chat-product-split-2026-11-07.md
 * splits them by owner.
 */
const installed = createRequire(import.meta.url);
const PACKAGES = [
    { name: 'ui-kit', root: dirname(installed.resolve('@sskrc/ui-kit/package.json')) },
    { name: 'ai-router-types', root: fileURLToPath(new URL('../../../../../apps/ai-types/', import.meta.url)) },
].map(({ name, root }) => {
    const exports = (JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')) as { exports: Record<string, string> }).exports;
    return { prefix: `@sskrc/${name}/`, root, exports };
});
/** Each of those packages' `src/`, where the chat may carry files from besides its own. */
export const packageSources = PACKAGES.map(({ root }) => join(root, 'src') + sep);
export const workspaceFile = (specifier: string): string | undefined => {
    const owner = PACKAGES.find(({ prefix }) => specifier.startsWith(prefix));
    const target = owner?.exports[`./${specifier.slice(owner.prefix.length)}`];
    return owner && target ? join(owner.root, target) : undefined;
};
