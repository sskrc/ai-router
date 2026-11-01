// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import SimulationCard from '../SimulationCard';
import { attachmentsToShow } from '../chatMessages';
import { traceItemFromResult } from '../chatStreamEvents';
import { ChatTransportError } from '../chatTransport';
import type { ChatHost } from '../chatHost';
import { fakeChatHost } from '../testing/fakeChatHost';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';

// The page the conversation holds, as the transport reads it (`null`: it cannot be read).
const api = { readPage: vi.fn() };
const transport = fakeChatTransport({
    readUrl: async (url) => {
        const page = await api.readPage(url);
        if (page === null) throw new ChatTransportError({ status: 404, message: 'gone' });
        return new TextEncoder().encode(page).buffer as ArrayBuffer;
    },
});
// Where the app serves the package's `simulation-host.html`: the chat has no address of its own.
const draw = (element: React.ReactNode, overrides: Partial<ChatHost> = { simulationPage: '/simulation-host.html' }) =>
    root.render(<WithChatHost host={fakeChatHost(overrides)} transport={transport}>{element}</WithChatHost>);

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
    api.readPage.mockReset();
    window.sessionStorage.clear();
});

afterEach(() => {
    act(() => root.unmount());
    host.remove();
});

const simulation = { id: 'sim-1', title: '振り子', size: 2048 };
const button = (label: string) => Array.from(host.querySelectorAll('button')).find((b) => b.textContent === label)!;

describe('SimulationCard', () => {
    it('shows the code first, with a word of what it is, and runs nothing until it is asked to (RS-28)', async () => {
        api.readPage.mockResolvedValue('<p id="src">x</p>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        expect(host.textContent).toContain('振り子');
        expect(host.textContent).toContain('chat.simulation.firstRun');
        expect(host.querySelector('pre')?.textContent).toBe('<p id="src">x</p>');
        expect(host.querySelector('iframe')).toBeNull();
    });

    it('is shown as before once the reader has run it: the code closed, nothing run by itself, in this tab', async () => {
        api.readPage.mockResolvedValue('<canvas></canvas>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        await act(async () => button('chat.simulation.run').click());
        expect(host.querySelector('iframe')).not.toBeNull();
        // The card drawn again (a reload of the conversation, another message): no first-run word, no code open, no frame.
        act(() => root.unmount());
        root = createRoot(host);
        api.readPage.mockClear();
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        expect(host.textContent).toContain('chat.simulation.note');
        expect(host.textContent).not.toContain('chat.simulation.firstRun');
        expect(host.querySelector('pre')).toBeNull();
        expect(host.querySelector('iframe')).toBeNull();
        expect(api.readPage).not.toHaveBeenCalled();
        // Another simulation is another code: shown first again.
        await act(async () => draw(<SimulationCard key="sim-2" simulation={{ ...simulation, id: 'sim-2' }} />));
        expect(host.textContent).toContain('chat.simulation.firstRun');
    });

    it('does not mix with "always allow": it is kept apart from the grants', async () => {
        api.readPage.mockResolvedValue('<canvas></canvas>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        await act(async () => button('chat.simulation.run').click());
        const keys = Object.keys(window.sessionStorage);
        expect(keys).toEqual(['aiChat.simulationsRun']);
        expect(keys.some((key) => key.startsWith('aiChat.alwaysAllow'))).toBe(false);
    });

    it('runs the page in the closed frame once the button is pressed', async () => {
        api.readPage.mockResolvedValue('<canvas></canvas>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        await act(async () => button('chat.simulation.run').click());
        expect(api.readPage).toHaveBeenCalledWith('/api/fs/ai/chat/attachments/sim-1');
        const frame = host.querySelector('iframe')!;
        expect(frame.getAttribute('src')).toBe('/simulation-host.html');
        expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
        await act(async () => button('chat.simulation.stop').click());
        expect(host.querySelector('iframe')).toBeNull();
    });

    it('enlarges the running page into a dialog and puts it back', async () => {
        api.readPage.mockResolvedValue('<canvas></canvas>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        expect(button('chat.simulation.expand')).toBeUndefined();
        await act(async () => button('chat.simulation.run').click());
        await act(async () => button('chat.simulation.expand').click());
        const dialog = document.body.querySelector('[role="dialog"]')!;
        expect(dialog.querySelector('iframe')).not.toBeNull();
        expect(host.querySelector('iframe')).toBeNull();
        await act(async () => (dialog.querySelector('button[aria-label="chat.simulation.collapse"]') as HTMLElement).click());
        expect(document.body.querySelector('[role="dialog"]')).toBeNull();
        expect(host.querySelector('iframe')).not.toBeNull();
    });

    it('shows the source without running it', async () => {
        api.readPage.mockResolvedValue('<p id="src">x</p>');
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        // Open the first time; hidden and shown again by the button.
        expect(host.querySelector('pre')?.textContent).toBe('<p id="src">x</p>');
        await act(async () => button('chat.simulation.hideSource').click());
        expect(host.querySelector('pre')).toBeNull();
        await act(async () => button('chat.simulation.showSource').click());
        expect(host.querySelector('pre')?.textContent).toBe('<p id="src">x</p>');
        expect(host.querySelector('iframe')).toBeNull();
    });

    it('runs the page where the app says it serves the host page', async () => {
        api.readPage.mockResolvedValue('<canvas></canvas>');
        await act(async () => draw(<SimulationCard simulation={simulation} />, { simulationPage: '/embed/pages/simulation-host.html' }));
        await act(async () => button('chat.simulation.run').click());
        expect(host.querySelector('iframe')!.getAttribute('src')).toBe('/embed/pages/simulation-host.html');
    });

    it('offers no Run when the app gives no page (there is no default), and still shows the source', async () => {
        api.readPage.mockResolvedValue('<p id="src">x</p>');
        await act(async () => draw(<SimulationCard simulation={simulation} />, {}));
        expect(button('chat.simulation.run')).toBeUndefined();
        expect(host.textContent).toContain('chat.simulation.unavailable');
        expect(host.textContent).not.toContain('chat.simulation.note');
        expect(host.textContent).not.toContain('chat.simulation.firstRun');
        expect(host.querySelector('pre')?.textContent).toBe('<p id="src">x</p>');
        expect(host.querySelector('iframe')).toBeNull();
    });

    it('says so when the page cannot be read, and runs nothing', async () => {
        api.readPage.mockResolvedValue(null);
        await act(async () => draw(<SimulationCard simulation={simulation} />));
        await act(async () => button('chat.simulation.run').click());
        expect(host.textContent).toContain('chat.simulation.unreadable');
        expect(host.querySelector('iframe')).toBeNull();
    });
});

describe('the simulation in the conversation', () => {
    it('is read from the tool result, and its page is not drawn as an attachment too', () => {
        const trace = traceItemFromResult({ type: 'tool_result', tool: 'create_simulation', call_id: 'c', step: 1, content: '', simulation: { id: 'sim-1', title: '振り子', size: 2048 } });
        expect(trace.simulation).toEqual(simulation);
        const attachment = (id: string) => ({ id, name: 'simulation.html', mime: 'text/html', size: 1, kind: 'document' as const });
        const message = {
            role: 'assistant' as const,
            content: '',
            toolTrace: [trace],
            attachments: [attachment('sim-1'), attachment('mine')],
        };
        expect(attachmentsToShow(message as never)?.map((a) => a.id)).toEqual(['mine']);
        expect(traceItemFromResult({ type: 'tool_result', tool: 'create_simulation', call_id: 'c', step: 1, content: '', simulation: { title: 'x' } }).simulation).toBeUndefined();
    });
});
