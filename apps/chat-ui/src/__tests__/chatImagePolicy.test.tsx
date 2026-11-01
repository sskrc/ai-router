import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import ToolTraceView from '../ToolTraceView';
import type { ToolTraceItem } from '../chatTypes';
import { isChatImageSrc } from '../chatImagePolicy';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { unsupportedTransport } from '../unsupportedTransport';
import { WithChatHost } from '../testing/WithChatHost';

const ORIGIN = 'https://rag.example';
const { attachmentUrl } = fakeChatTransport();

describe('isChatImageSrc', () => {
    // security-review-fixes-2026-10-07.md SC-53: the chat draws its own pictures
    // only; another URL of this origin is a cookie-carrying GET.
    it('takes the chat attachments, data: and blob: from this origin', () => {
        for (const src of [
            '/api/fs/ai/chat/attachments/abc123',
            `${ORIGIN}/api/fs/ai/chat/attachments/abc123`,
            'data:image/png;base64,AAAA',
            `blob:${ORIGIN}/0b3c7d1e-0000-4000-8000-000000000000`,
        ]) {
            expect(isChatImageSrc(src, attachmentUrl, ORIGIN), src).toBe(true);
        }
    });

    it('refuses the rest of this origin and every other host', () => {
        for (const src of [
            '/api/auth/logout',
            '/api/auth/frontchannel-logout?sid=x',
            '/api/fs/files/abc/thumbnail',
            '/api/fs/ai/chat/attachments/',
            '/api/fs/ai/chat/attachments/a/b',
            '/api/fs/ai/chat/attachments/../../../auth/logout',
            '/api/fs/ai/chat/attachments/%2e%2e/%2e%2e/%2e%2e/auth/logout',
            '/api/fs/ai/chat/attachments/abc?x=1',
            'images/a.png',
            'https://evil.example/p.png?q=secret',
            '//evil.example/p.png',
            'blob:https://evil.example/0b3c7d1e',
        ]) {
            expect(isChatImageSrc(src, attachmentUrl, ORIGIN), src).toBe(false);
        }
    });
});

describe('a transport that serves no pictures of its own', () => {
    // RS-24: the draw of a message with a same-origin picture threw for an app whose `attachmentUrl`
    // refused, and the whole chat went with it.
    it('has no picture of the chat\'s own, and a draw does not throw', () => {
        const { attachmentUrl: none } = unsupportedTransport();
        for (const src of ['/x.png', '/api/fs/ai/chat/attachments/abc', 'data:image/png;base64,AAAA', 'https://evil.example/p.png']) {
            expect(() => isChatImageSrc(src, none, ORIGIN), src).not.toThrow();
        }
        expect(isChatImageSrc('/x.png', none, ORIGIN)).toBe(false);
        expect(isChatImageSrc('/attachments/abc', none, ORIGIN)).toBe(false);
        expect(isChatImageSrc('data:image/png;base64,AAAA', none, ORIGIN), 'a picture this page made is still the chat\'s').toBe(true);
        // One whose `attachmentUrl` still throws (an app that wrote its own) does not take the draw down either.
        const throwing = () => {
            throw new Error('refused');
        };
        expect(isChatImageSrc('/x.png', throwing, ORIGIN)).toBe(false);
    });
});

const noop = () => undefined;

describe('the tool trace image grid', () => {
    afterEach(() => {
        vi.unstubAllGlobals();
    });

    // SC-52: a search's or an MCP server's image results are links; nothing
    // is fetched from where they point.
    it('draws no picture from elsewhere', () => {
        // The suite runs without a DOM; the grid asks the page's origin.
        vi.stubGlobal('window', { location: { origin: ORIGIN } });
        const trace: ToolTraceItem = {
            type: 'tool_result',
            tool: 'web_search',
            call_id: 'c1',
            step: 1,
            content: 'results',
            images: [{
                title: 'cat',
                thumbnail_url: 'https://evil.example/t.png?q=secret',
                image_url: 'https://evil.example/i.png?q=secret',
                page_url: 'https://evil.example/page',
            }, {
                // The server fetched this one and filed its copy in the
                // conversation (chat-ui-feedback-2026-10-29.md U7).
                title: 'dog',
                thumbnail_url: 'https://evil.example/d.png',
                image_url: 'https://evil.example/d.png',
                thumbnail_id: 'att-dog',
                page_url: 'https://evil.example/dog',
            }],
        };
        const html = renderToStaticMarkup(
            <WithChatHost>
                <ToolTraceView
                    traces={[trace]}
                    isMobile={false}
                    jobRows={{ rowFor: () => ({ kind: 'unknown' }) }}
                    onExecuteOperation={async () => undefined}
                    onRejectOperation={noop}
                    onAnswerQuestion={noop}
                    onAllowKindAlways={noop}
                    onOpenVideoAt={noop}
                />
            </WithChatHost>,
        );
        expect(html).not.toMatch(/<img[^>]+evil\.example/);
        // A picture it cannot draw is left out, not drawn as an empty frame.
        expect(html).not.toContain('href="https://evil.example/page"');
        expect(html).toContain('href="https://evil.example/dog"');
        expect(html).toMatch(/<img[^>]+src="\/api\/fs\/ai\/chat\/attachments\/att-dog"/);
    });
});
