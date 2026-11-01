import { useRef, useState } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import type { ChatAttachment, PresentedFileItem } from './chatTypes';
import { previewablePresentedFiles, resolvePresentedFile } from './chatMessages';
import { useChatTransport, type ChatFileRecord } from './chatTransport';

interface ChatPreviewTarget {
    uuid: string;
    filename: string;
    record?: ChatFileRecord;
    /** The openable cards of the same message, so the overlay pages through them like the explorer does. */
    siblings: PresentedFileItem[];
    index: number;
    /** Open a video at this moment (a `video_frames` still was clicked). */
    videoStartMs?: number;
}

/**
 * A file the chat mentioned, open in the file preview over the chat; or a
 * score the chat kept (a music generation's `.abc` with no file of its own),
 * open in the score viewer over the chat (`ChatScoreDialog`).
 *
 * The overlay sits in the host's `BackLayer` for as long as `isOpen`, so Back
 * closes the preview rather than leaving the chat; paging keeps the overlay
 * (and the layer). Each open resolves the app's record of the file first, so the overlay
 * takes the same path as the explorer's preview (storage mode, size, MIME,
 * preview URLs); a slower answer for an earlier click is dropped.
 */
export const useChatFilePreview = () => {
    const transport = useChatTransport();
    const [target, setTarget] = useState<ChatPreviewTarget | null>(null);
    const [score, setScore] = useState<ChatAttachment | null>(null);
    const requestSeqRef = useRef(0);

    const openResolved = (uuid: string, build: (record: ChatFileRecord | undefined) => ChatPreviewTarget) => {
        const requestSeq = ++requestSeqRef.current;
        void resolvePresentedFile(transport, uuid).then((record) => {
            if (requestSeqRef.current === requestSeq) setTarget(build(record));
        });
    };

    const open = useEventCallback((file: PresentedFileItem, items: PresentedFileItem[] = [file]) => {
        const uuid = file.uuid?.trim();
        if (!uuid || file.is_dir) return;
        const filename = file.filename || file.path || 'File';
        const siblings = previewablePresentedFiles(items);
        const index = Math.max(0, siblings.indexOf(file));
        openResolved(uuid, (record) => ({ uuid, filename, record, siblings, index }));
    });

    // A `video_frames` still opens its video at the moment it was taken.
    const openVideoAt = useEventCallback((uuid: string, seconds: number) => {
        openResolved(uuid, (record) => ({
            uuid,
            filename: record?.name || 'Video',
            record,
            siblings: [],
            index: 0,
            videoStartMs: Math.max(0, Math.round(seconds * 1000)),
        }));
    });

    // A score filed in a folder is a file: the preview opens it, as the
    // explorer does. One kept in the conversation is read from there.
    const openScore = useEventCallback((attachment: ChatAttachment) => {
        if (attachment.fileUuid) {
            open({ uuid: attachment.fileUuid, filename: attachment.name, path: attachment.name });
            return;
        }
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
        /** The score kept in the conversation that is open, if one is. */
        score,
        open,
        openVideoAt,
        openScore,
        move,
        hasPrev: Boolean(target && target.index > 0),
        hasNext: Boolean(target && target.index < target.siblings.length - 1),
        /** Something is laid over the chat: the file, or the score. */
        isOpen: target !== null || score !== null,
        reset,
    };
};
