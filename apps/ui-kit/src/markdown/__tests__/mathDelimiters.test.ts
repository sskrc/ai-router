import { describe, expect, it } from 'vitest';
import katex from 'katex';
import { convertMathDelimiters, normalizeLlmMathDelimiters } from '../mathDelimiters';

// What the one-pass rewriting replaced: two lazy regular expressions. They are the reference the new one is held to on every
// string of a small alphabet, and what its time is measured against (U-2).
const reference = (text: string): string =>
    text
        .replace(/\\\[([\s\S]+?)\\\]/g, (_match, expression: string) => `\n$$\n${expression.trim()}\n$$\n`)
        .replace(/\\\(([^\n]+?)\\\)/g, (_match, expression: string) => `$${expression.trim()}$`);

const took = (run: () => void): number => {
    const start = performance.now();
    run();
    return performance.now() - start;
};

describe('math delimiters', () => {
    it('are rewritten as they were', () => {
        expect(convertMathDelimiters('a \\(x^2\\) b')).toBe('a $x^2$ b');
        expect(convertMathDelimiters('\\[ E=mc^2 \\]')).toBe('\n$$\nE=mc^2\n$$\n');
        expect(convertMathDelimiters('\\(a\nb\\)')).toBe('\\(a\nb\\)');
        expect(normalizeLlmMathDelimiters('`\\(x\\)` and \\(y\\)\n```\n\\[z\\]\n```')).toBe('`\\(x\\)` and $y$\n```\n\\[z\\]\n```');
        expect(normalizeLlmMathDelimiters('no math here')).toBe('no math here');
    });

    it('give what the regular expressions gave, on every string of a small alphabet', () => {
        const alphabet = ['\\', '[', ']', '(', ')', 'a', '\n', ' '];
        // Every string of up to 7 of 8 characters, and a long run of random ones.
        const all = (length: number): string[] => (length === 0 ? [''] : all(length - 1).flatMap((head) => alphabet.map((c) => head + c)));
        for (const text of [...all(0), ...all(1), ...all(2), ...all(3), ...all(4), ...all(5), ...all(6)]) {
            expect(convertMathDelimiters(text), JSON.stringify(text)).toBe(reference(text));
        }
        let seed = 7;
        const next = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff);
        for (let round = 0; round < 3000; round += 1) {
            const length = 8 + (next() % 40);
            let text = '';
            for (let at = 0; at < length; at += 1) text += alphabet[next() % alphabet.length];
            expect(convertMathDelimiters(text), JSON.stringify(text)).toBe(reference(text));
        }
    });

    it('take time in proportion to the text, not to its square (U-2)', () => {
        for (const opener of ['\\[', '\\(', '\\(a\n', '\\[a\\(']) {
            const text = opener.repeat(Math.ceil(400_000 / opener.length));
            const elapsed = took(() => normalizeLlmMathDelimiters(text));
            // The regular expressions took seconds on 80,000 characters of these; this is one pass.
            expect(elapsed, `${JSON.stringify(opener)} x ${text.length / opener.length}: ${elapsed} ms`).toBeLessThan(500);
        }
        // Openers on many lines, with the one closer a long way off, are not searched for again from each line.
        const spread = '\\(a\n'.repeat(100_000) + '\\)';
        expect(took(() => convertMathDelimiters(spread))).toBeLessThan(500);
    });
});

describe('what KaTeX is held to', () => {
    // The limits the preview passes (`KATEX_LIMITS`): the same values, so a change of one is a change here.
    const limits = { maxSize: 50, maxExpand: 500, trust: false, throwOnError: false } as const;

    it('makes no box larger than the limit, and stops a macro that grows', () => {
        const big = katex.renderToString('\\rule{1000em}{1000em}', { ...limits });
        expect(big).not.toMatch(/height:\s*1000em|width:\s*1000em/);
        const growing = katex.renderToString('\\def\\a{\\a\\a}\\a', { ...limits });
        expect(growing.length).toBeLessThan(5000);
    });
});
