import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import ReactMarkdown from 'react-markdown';
import { GROWI_REMARK_PLUGINS } from '../remarkPipeline';

const render = (markdown: string) => renderToStaticMarkup(
    <ReactMarkdown remarkPlugins={GROWI_REMARK_PLUGINS}>{markdown}</ReactMarkdown>,
);

// Plain CommonMark leaves the asterisks in all of these.
describe('CJK emphasis', () => {
    it('closes ** after a closing bracket that a letter follows', () => {
        // The sentence that turned up in the AI chat on 2026-09-23.
        expect(render('**「一般的には東京が首都とされていますが…」**と答えた。'))
            .toContain('<strong>「一般的には東京が首都とされていますが…」</strong>と答えた。');
    });

    it('closes ** after 。 and opens it after a letter', () => {
        expect(render('これは**重要です。**次に進む。')).toContain('これは<strong>重要です。</strong>次に進む。');
    });

    it('opens ** before an opening bracket that follows a letter', () => {
        expect(render('答えは**（東京）**です')).toContain('答えは<strong>（東京）</strong>です');
    });

    it('closes ~~ the same way', () => {
        expect(render('~~「旧仕様」~~は廃止')).toContain('<del>「旧仕様」</del>は廃止');
    });

    it('leaves ASCII emphasis and literal asterisks as they were', () => {
        expect(render('a **b** c')).toContain('a <strong>b</strong> c');
        expect(render('2 ** 3 = 8')).toContain('2 ** 3 = 8');
        expect(render('snake_case_name')).toContain('snake_case_name');
    });
});
