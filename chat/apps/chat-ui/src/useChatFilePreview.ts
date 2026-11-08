import { useState } from 'react';
import useEventCallback from '@sskrc/ui-kit/hooks/useEventCallback';
import type { AppFile, ChatAttachment } from './chatTypes';
import { previewableAppFiles } from './chatMessages';
import { useChatHost } from './chatHost';

interface ChatPreviewTarget {
    file: AppFile;
    /** The openable cards of the same message, so the overlay pages through them like the app's own list does. */
    siblings: AppFile[];
    index: number;
}

/**
 * What the chat lays over itself: a file of the app's that an answer pointed
 * at, open in the app's viewer (`ChatHost.FilePreview`); or a score (a music
 * generation's `.abc`), open in the chat's own score viewer (`ChatScoreDialog`).
 *
 * The overlay sits in the app's `BackLayer`, when it gives one, for as long as
 * `isOpen`, so Back closes the preview rather than leaving the chat; paging
 * keeps the overlay (and the layer). An app with no viewer opens no file: the
 * cards offer no click (`PresentedFiles`), and `open` does nothing.
 */
export const useChatFilePreview = () => {
    const { FilePreview } = useChatHost();
    const [target, setTarget] = useState<ChatPreviewTarget | null>(null);
    const [score, setScore] = useState<ChatAttachment | null>(null);

    const open = useEventCallback((file: AppFile, items: AppFile[] = [file]) => {
        if (!FilePreview || file.kind === 'folder') return;
        const siblings = previewableAppFiles(items);
        const index = Math.max(0, siblings.indexOf(file));
        setScore(null);
        setTarget({ file, siblings, index });
    });

    // A score is read from where it is (the conversation, or the app's file a job made) and drawn by the chat.
    const openScore = useEventCallback((attachment: ChatAttachment) => {
        setTarget(null);
        setScore(attachment);
    });

    const move = useEventCallback((delta: number) => {
        if (!target) return;
        const next = target.siblings[target.index + delta];
        if (next) open(next, target.siblings);
    });

    const reset = useEventCallback(() => {
        setTarget(null);
        setScore(null);
    });

    return {
        target,
        /** The score that is open, if one is. */
        score,
        open,
        openScore,
        move,
        hasPrev: Boolean(target && target.index > 0),
        hasNext: Boolean(target && target.index < target.siblings.length - 1),
        /** Something is laid over the chat: the file, or the score. */
        isOpen: target !== null || score !== null,
        reset,
    };
};
