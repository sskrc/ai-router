// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChatPreferences } from '@sskrc/ai-router-types/aiApi';

import ChatInstructionsDialog from '../ChatInstructionsDialog';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';

const api = { get: vi.fn(), put: vi.fn() };
const transport = fakeChatTransport({
    getPreferences: async () => (await api.get()).data,
    setCustomInstructions: async (text) => (await api.put(text)).data,
});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const prefs = (extra: Partial<ChatPreferences> = {}): ChatPreferences => ({
    custom_instructions: '', enabled: true, max_chars: 10, prompt_section: '', ...extra,
});

let host: HTMLElement;
let root: Root;

beforeEach(() => {
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
    api.get.mockReset();
    api.put.mockReset();
});

afterEach(() => {
    act(() => root.unmount());
    host.remove();
});

const render = async () => {
    await act(async () => root.render(<WithChatHost transport={transport}><ChatInstructionsDialog onClose={() => undefined} /></WithChatHost>));
};
const type = async (text: string) => {
    const box = document.querySelector('textarea')!;
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
    await act(async () => {
        setter.call(box, text);
        box.dispatchEvent(new Event('input', { bubbles: true }));
    });
};
const button = (label: string) => Array.from(document.querySelectorAll('button')).find((b) => b.textContent === label)!;

describe('ChatInstructionsDialog', () => {
    it('says so while the admin has the feature off', async () => {
        api.get.mockResolvedValue({ data: prefs({ enabled: false }) });
        await render();
        expect(document.querySelector('[role=note]')?.textContent).toBe('chat.instructions.off');
    });

    it('saves the text and shows what the model is given', async () => {
        api.get.mockResolvedValue({ data: prefs() });
        api.put.mockResolvedValue({ data: prefs({ custom_instructions: '短く', prompt_section: '<user_instructions>\n短く\n</user_instructions>' }) });
        await render();
        await type('短く');
        await act(async () => button('common.save').click());
        expect(api.put).toHaveBeenCalledWith('短く');
        expect(document.querySelector('pre')?.textContent).toContain('短く');
    });

    it('does not send past the limit', async () => {
        api.get.mockResolvedValue({ data: prefs() });
        await render();
        await type('あ'.repeat(11));
        expect(button('common.save').disabled).toBe(true);
    });
});
