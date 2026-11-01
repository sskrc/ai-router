import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import GrowiMarkdownPreview from '../GrowiMarkdownPreview';
import { isLocalImageSrc } from '../imagePolicy';
import { PlantUmlServerContext, type PlantUmlServer } from '../plantUmlServer';

// security-review-2026-10-06.md SR-6: a reply in the AI chat must not load an
// image from elsewhere by itself.

const ORIGIN = 'https://rag.example';
const allowLocal = (src: string) => isLocalImageSrc(src, ORIGIN);

const render = (markdown: string, allowImageSrc: ((src: string) => boolean) | null = allowLocal) =>
    renderToStaticMarkup(
        <GrowiMarkdownPreview content={markdown} variant="dark" zoomableMedia allowImageSrc={allowImageSrc ?? undefined} />,
    );

describe('isLocalImageSrc', () => {
    it('takes this origin, data: and blob: from this origin', () => {
        for (const src of [
            '/api/fs/files/abc/thumbnail',
            'images/a.png',
            `${ORIGIN}/api/fs/ai/chat/attachments/1`,
            'data:image/png;base64,AAAA',
            `blob:${ORIGIN}/0b3c7d1e-0000-4000-8000-000000000000`,
        ]) {
            expect(isLocalImageSrc(src, ORIGIN), src).toBe(true);
        }
    });

    it('refuses every spelling of another host', () => {
        for (const src of [
            'https://evil.example/p.png?q=secret',
            'http://rag.example/p.png',
            '//evil.example/p.png',
            '\\\\evil.example/p.png',
            '/\\evil.example/p.png',
            'blob:https://evil.example/0b3c7d1e',
            'https://rag.example.evil.example/p.png',
        ]) {
            expect(isLocalImageSrc(src, ORIGIN), src).toBe(false);
        }
    });
});

describe('GrowiMarkdownPreview with allowImageSrc', () => {
    it('draws an image from elsewhere as a link, not an <img>', () => {
        const html = render('look ![the chart](https://evil.example/p.png?q=secret)');
        expect(html).not.toContain('<img');
        expect(html).toContain('href="https://evil.example/p.png?q=secret"');
        expect(html).toContain('>the chart</a>');
    });

    it('does the same for raw HTML in the reply', () => {
        const html = render('<img src="https://evil.example/p.png?q=secret" alt="x">');
        expect(html).not.toContain('<img');
        expect(html).toContain('href="https://evil.example/p.png?q=secret"');
    });

    it('keeps the link text only when the image is already inside a link', () => {
        const html = render('[![badge](https://evil.example/b.svg)](https://example.org/)');
        expect(html).not.toContain('<img');
        expect(html).not.toContain('href="https://evil.example/b.svg"');
        expect(html).toContain('href="https://example.org/"');
    });

    it('still draws an image from this origin', () => {
        expect(render('![figure](/api/fs/ai/chat/attachments/1)')).toContain('<img src="/api/fs/ai/chat/attachments/1"');
    });

    it('leaves a file preview (no policy) as it was', () => {
        expect(render('![x](https://example.org/p.png)', null)).toContain('<img src="https://example.org/p.png"');
    });

    const renderPlantUml = (server: PlantUmlServer | null) => {
        const preview = <GrowiMarkdownPreview content={'```plantuml\nAlice -> Bob: secret\n```'} variant="dark" allowImageSrc={allowLocal} />;
        return renderToStaticMarkup(server ? <PlantUmlServerContext.Provider value={server}>{preview}</PlantUmlServerContext.Provider> : preview);
    };

    it('does not send a PlantUML diagram to a server elsewhere', () => {
        const html = renderPlantUml({ status: 'ready', url: 'https://plantuml.example/svg/' });
        expect(html).not.toContain('<img');
        expect(html).toContain('Alice -&gt; Bob: secret');
        expect(html).toContain('href="https://plantuml.example/svg/');
    });

    it('draws a PlantUML diagram whose server is this origin', () => {
        expect(renderPlantUml({ status: 'ready', url: `${ORIGIN}/plantuml/svg/` })).toContain(`<img src="${ORIGIN}/plantuml/svg/`);
    });

    it('sends nothing anywhere when the app names no PlantUML server', () => {
        for (const html of [renderPlantUml(null), renderPlantUml({ status: 'unavailable', reason: 'disabled' })]) {
            expect(html).not.toContain('<img');
            expect(html).toContain('external-service-unavailable');
            expect(html).toContain('Alice -&gt; Bob: secret');
        }
    });

    it('draws nothing while the app has not said', () => {
        expect(renderPlantUml({ status: 'loading' })).not.toContain('Alice');
    });
});
