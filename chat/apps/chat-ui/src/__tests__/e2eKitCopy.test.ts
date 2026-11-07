import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/**
 * `chat/apps/e2e-kit/chrome.mjs` is a copy of AI-Router's `apps/e2e-kit/chrome.mjs`
 * (P4 of chat-product-split-2026-11-07.md), which is a copy of the generic half of
 * RAG-System's `apps/frontend-web/e2e/lib.mjs` (the Chrome of the checks and what
 * acts on a page). The chat's checks (`examples/check.mjs`, the minimal chat's
 * `check/check.mjs`) read this one, so that they read no file of AI-Router's tree.
 * A fix to one has to reach the others, and the repositories cannot read each
 * other's file, so each holds its own copy to the same fingerprint of the functions
 * below. The same test, with the same list and fingerprint, is the admin screen's
 * `src/e2eKitCopy.test.ts` in AI-Router and RAG-System's
 * `apps/frontend-web/src/__tests__/e2eLibCopy.test.ts`.
 *
 * When this fails, the helpers changed here: make the same change to the other
 * copies, then replace the fingerprint in every test.
 */

const GENERIC = ['sleep', 'launch', 'evaluate', 'waitFor', 'frames', 'boxOf', 'byText', 'byLabel', 'clickAt', 'click', 'dblclick', 'selectRow', 'openRow', 'key', 'wheel', 'shot', 'text', 'stepper', 'save', 'tap', 'tapAt', 'touchDrag', 'pinch', 'doubleTap', 'openTouch'];
const FINGERPRINT = 'ff5345c40dea3a76';

/** The top-level declaration of an exported helper: from its line to the next line that starts at the margin. */
const declaration = (text: string, name: string): string => {
    const lines = text.split('\n');
    const start = lines.findIndex((line) => new RegExp(`^export (async )?function ${name}\\b|^export const ${name} =`).test(line));
    if (start < 0) throw new Error(`${name} is not an exported helper of the file: the list above has to follow it`);
    let end = start + 1;
    while (end < lines.length && !/^[^\s})\]]/.test(lines[end])) end += 1;
    return lines.slice(start, end).join('\n').trimEnd();
};

describe('the browser helpers the chat\'s checks share with AI-Router\'s and RAG-System\'s', () => {
    it('are the text the copy was made from (change every copy, then the fingerprint in every test)', () => {
        const text = readFileSync(fileURLToPath(new URL('../../../e2e-kit/chrome.mjs', import.meta.url)), 'utf8');
        const fingerprint = createHash('sha256').update(GENERIC.map((name) => declaration(text, name)).join('\n\n')).digest('hex').slice(0, 16);
        expect(fingerprint).toBe(FINGERPRINT);
    });
});
