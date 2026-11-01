// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
let blocked: string | null = null;
vi.mock('../useMediaAvailability', () => ({
    useMediaAvailability: () => ({ available: blocked === null, reason: blocked }),
}));

const { default: ComposerSendButton } = await import('../ComposerSendButton');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
    blocked = null;
    host = document.createElement('div');
    root = createRoot(host);
});

afterEach(() => {
    act(() => root.unmount());
});

const draw = (props: { loading?: boolean; hasContent?: boolean; serverReady?: boolean; speechReady?: boolean }) => {
    const onSend = vi.fn();
    const toggle = vi.fn();
    act(() => root.render(
        <ComposerSendButton
            loading={props.loading ?? false}
            hasContent={props.hasContent ?? false}
            onSend={onSend}
            conversation={{ phase: 'off', toggle, speechReady: props.speechReady ?? true, voices: [], voice: null, selectVoice: () => undefined }}
            serverReady={props.serverReady ?? true}
        />,
    ));
    const button = host.querySelector('button')!;
    return { button, onSend, toggle };
};

// chat-voice-call-2026-10-24.md: the empty box's send button opens the spoken conversation.
describe('ComposerSendButton', () => {
    it('opens the spoken conversation when the box is empty', () => {
        const { button, onSend, toggle } = draw({});
        expect(button.getAttribute('aria-label')).toBe('chat.voiceChat.start');
        act(() => button.click());
        expect(toggle).toHaveBeenCalledTimes(1);
        expect(onSend).not.toHaveBeenCalled();
    });

    it('sends when the box has something, and stops a turn that answers', () => {
        const typed = draw({ hasContent: true });
        expect(typed.button.getAttribute('aria-label')).toBe('chat.send');
        act(() => typed.button.click());
        expect(typed.onSend).toHaveBeenCalledTimes(1);
        expect(typed.toggle).not.toHaveBeenCalled();
        const answering = draw({ loading: true });
        expect(answering.button.getAttribute('aria-label')).toBe('chat.stop');
    });

    // ai-feature-availability-2026-10-27.md: without a whisper or a speech
    // engine that answers, the empty box shows the send button, off.
    it('is the send button, off, where the server cannot hold the conversation', () => {
        for (const props of [{ serverReady: false }, { speechReady: false }]) {
            const { button, onSend, toggle } = draw(props);
            expect(button.getAttribute('aria-label')).toBe('chat.send');
            expect(button.disabled).toBe(true);
            act(() => button.click());
            expect(onSend).not.toHaveBeenCalled();
            expect(toggle).not.toHaveBeenCalled();
        }
        const typed = draw({ serverReady: false, hasContent: true });
        expect(typed.button.disabled).toBe(false);
    });

    it('is off, saying why, where the browser cannot record', () => {
        blocked = 'no microphone here';
        const { button } = draw({});
        expect(button.disabled).toBe(true);
        expect(button.title).toBe('no microphone here');
    });
});
