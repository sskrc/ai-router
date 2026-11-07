/**
 * Reading the chat's server-sent events.
 *
 * Two places read the same stream: the turn this tab sends, and a turn it
 * joins after the fact (`GET /ai/chat/sessions/:id/stream`, which replays the
 * events from the start). Both hand every event to the same renderer, so the
 * parsing lives here once.
 */

import type { ScreenEvent } from '@sskrc/ai-router-types/turn';

/**
 * Read `body` until the `done` event or the end of the stream, handing each
 * other event to `onEvent`. The events are the server's types
 * (`ai-types/turn`, made from the harness's Rust). Returns whether `done` arrived — a stream that
 * ends without it was cut off, and what it drew may be incomplete.
 */
export const readChatEvents = async (
    body: ReadableStream<Uint8Array> | null | undefined,
    onEvent: (event: ScreenEvent) => void,
): Promise<boolean> => {
    const reader = body?.getReader();
    if (!reader) return false;
    const decoder = new TextDecoder();
    let buffer = '';
    while (true) {
        const { done, value } = await reader.read();
        if (value) {
            buffer += decoder.decode(value, { stream: true });
        }
        while (true) {
            const eventBoundary = buffer.indexOf('\n\n');
            if (eventBoundary === -1) break;
            const rawEvent = buffer.slice(0, eventBoundary).trim();
            buffer = buffer.slice(eventBoundary + 2);
            if (!rawEvent) continue;
            const dataStr = rawEvent
                .split('\n')
                .filter((line) => line.startsWith('data:'))
                .map((line) => line.slice(5).trimStart())
                .join('\n')
                .trim();
            if (!dataStr) continue;
            let parsed: ScreenEvent;
            try {
                parsed = JSON.parse(dataStr) as ScreenEvent;
            } catch (error) {
                console.warn('Streaming parse error:', error, dataStr);
                continue;
            }
            if (parsed.type === 'done') {
                void reader.cancel().catch(() => undefined);
                return true;
            }
            onEvent(parsed);
        }
        if (done) return false;
    }
};
