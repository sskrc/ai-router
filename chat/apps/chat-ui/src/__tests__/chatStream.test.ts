import { describe, expect, it } from 'vitest';
import { readChatEvents } from '../chatStream';

const streamOf = (chunks: string[]) =>
    new ReadableStream<Uint8Array>({
        start(controller) {
            const encoder = new TextEncoder();
            for (const chunk of chunks) controller.enqueue(encoder.encode(chunk));
            controller.close();
        },
    });

describe('readChatEvents', () => {
    it('hands over every event before done, however the bytes were split', async () => {
        const events: Record<string, unknown>[] = [];
        const done = await readChatEvents(
            streamOf([
                'data: {"type":"draft_token","content":"こん',
                'にちは"}\n\ndata: {"type":"context","prompt_tokens":7}\n',
                '\ndata: {"type":"done"}\n\ndata: {"type":"after"}\n\n',
            ]),
            (event) => events.push(event),
        );
        expect(done).toBe(true);
        expect(events.map((event) => event.type)).toEqual(['draft_token', 'context']);
        expect(events[0].content).toBe('こんにちは');
    });

    it('reports a stream that ended without done', async () => {
        const events: Record<string, unknown>[] = [];
        const done = await readChatEvents(
            streamOf(['data: {"type":"status"}\n\n', 'data: not json\n\n']),
            (event) => events.push(event),
        );
        expect(done).toBe(false);
        expect(events).toHaveLength(1);
    });

    it('treats a missing body as a cut-off stream', async () => {
        expect(await readChatEvents(null, () => undefined)).toBe(false);
    });
});
