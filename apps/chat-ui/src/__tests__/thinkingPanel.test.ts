import { describe, expect, it } from 'vitest';
import { thinkingTail, tickerLines } from '../thinkingText';

describe('the thinking card', () => {
    it('folds to a window on the last two lines that are not blank', () => {
        const text = '一\r\n二\n\n  \n三';
        expect(tickerLines(text, false)).toEqual({ lines: [{ start: 3, text: '二' }, { start: 9, text: '三' }], open: false });
        expect(tickerLines('', true)).toEqual({ lines: [], open: false });
    });

    it('keeps a line open while it is written, until a line break follows it', () => {
        expect(tickerLines('一\n二の途中', true).open).toBe(true);
        expect(tickerLines('一\n二\n', true).open).toBe(false);
        expect(tickerLines('一\n二\n\n  ', true)).toEqual({ lines: [{ start: 0, text: '一' }, { start: 2, text: '二' }], open: false });
        expect(tickerLines('一\n二の途中', false).open).toBe(false);
    });

    it('knows a line by where it starts, which stays as the text grows', () => {
        const before = tickerLines('一\n二\n三', true).lines.map((line) => line.start);
        const after = tickerLines('一\n二\n三\n四', true).lines.map((line) => line.start);
        expect(before).toEqual([2, 4]);
        expect(after).toEqual([4, 6]);
    });

    it('opens on the last lines and counts the ones before', () => {
        const text = Array.from({ length: 30 }, (_, index) => `行 ${index + 1}`).join('\n') + '\n\n';
        const tail = thinkingTail(text, 20);
        expect(tail.hidden).toBe(10);
        expect(tail.text.split('\n')).toHaveLength(20);
        expect(tail.text.startsWith('行 11\n')).toBe(true);
        expect(thinkingTail('短い', 20)).toEqual({ text: '短い', hidden: 0 });
    });
});
