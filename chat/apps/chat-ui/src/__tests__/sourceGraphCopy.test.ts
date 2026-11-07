import { describe, expect, it } from 'vitest';
import { specifiersOfText } from './sourceGraph';

/**
 * `specifiersOfText` reads which modules a source names. RAG-System's web app
 * keeps the same reading as `src/__tests__/sourceImports.ts` for its own
 * boundary tests (a copy: the two repositories cannot share a file), and holds
 * it to the same cases as this one in `sourceImportsCopy.test.ts`. A source
 * that one reading finds and the other misses is how an import slips past one
 * boundary test; when this fails, make the same change to the other copy and
 * to the case list of both tests.
 */

const SOURCE = `
import a from './a';
import type { B } from '../b';
import './effect';
export { c } from './c';
export * from './d';
const later = () => import('./e');
const old = require('./f');
vi.mock('./g');
vi.doMock('./h');
const real = await vi.importActual('./i');
const other = await vi.importMock('./j');
type T = import('./k').K;
// import './in-a-comment';
const text = "import './in-a-string'";
`;

describe('the reading of what a source imports', () => {
    it('finds every form a module is named in, and nothing in a comment or a string', () => {
        expect(specifiersOfText('source.ts', SOURCE)).toEqual(['./a', '../b', './effect', './c', './d', './e', './f', './g', './h', './i', './j', './k']);
    });
});
