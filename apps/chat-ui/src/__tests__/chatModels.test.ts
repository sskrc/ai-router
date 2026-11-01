import { describe, expect, it } from 'vitest';
import { answeringRowLabel, bundleCapabilities, splitModels, windowLabel } from '../chatModels';
import type { ChatModelOption } from '../chatTypes';

const model = (id: string, extra: Partial<ChatModelOption> = {}): ChatModelOption => ({
    id, label: `label-${id}`, provider: 'ollama', model: id, group: 'gpu1', kind: 'row', members: [], caption: false, chat_default: false, reachable: true, thinking: null, thinking_levels: [], thinking_level: null, images: null, context_length: null, ...extra,
});
const bundle = (id: string, members: string[], extra: Partial<ChatModelOption> = {}): ChatModelOption => model(id, { kind: 'bundle', provider: 'bundle', members, ...extra });

describe('chatModels', () => {
    it('splits the menu into its rows and its bundles, and reads an entry with no kind as a row', () => {
        const bare = { ...model('bare'), kind: undefined } as unknown as ChatModelOption;
        const { rows, bundles } = splitModels([model('a'), bundle('ab', ['a']), bare]);
        expect(rows.map((entry) => entry.id)).toEqual(['a', 'bare']);
        expect(bundles.map((entry) => entry.id)).toEqual(['ab']);
    });

    it('names what a bundle can do, leaving out what is not known', () => {
        expect(bundleCapabilities(bundle('x', ['a'], { images: true, thinking: 'toggle', context_length: 8192 }))).toEqual({ images: true, thinking: true, window: 8192 });
        expect(bundleCapabilities(bundle('x', ['a'], { images: null, thinking: null, thinking_levels: ['low'] }))).toEqual({ images: false, thinking: true, window: null });
        expect(bundleCapabilities(bundle('x', ['a'], { thinking: 'none' }))).toMatchObject({ thinking: false });
        expect([8192, 32768, 131072, 100].map(windowLabel)).toEqual(['8K', '32K', '128K', '1K']);
    });

    // The row that answered is named only in a conversation on a bundle.
    it('names the answering row only where the conversation is on a bundle', () => {
        const models = [model('a'), model('b'), bundle('ab', ['a', 'b'])];
        expect(answeringRowLabel(models, models[2], 'b')).toBe('label-b');
        expect(answeringRowLabel(models, models[0], 'b')).toBeUndefined();
        expect(answeringRowLabel(models, models[2], undefined)).toBeUndefined();
        // A row that is not in the menu now (its server is down) is named by its id.
        expect(answeringRowLabel(models, models[2], 'down')).toBe('down');
        // A bundle's id is not a row's.
        expect(answeringRowLabel(models, models[2], 'ab')).toBe('ab');
    });
});
