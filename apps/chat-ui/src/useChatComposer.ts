import type React from 'react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import useTimedNotice from './useTimedNotice';
import type { ChatAttachment } from './chatTypes';
import { attachmentsBackInComposer, readAttachmentFiles, revokeAttachmentPreviewUrl } from './chatAttachments';
import { isChatAbort, isChatTransportError, useChatTransport } from './chatTransport';
import { appendDictation } from './voiceRecording';

/**
 * The message being written: its text and attachments, the recordings
 * uploading ahead of it, and the drop, paste and file-picker ways in.
 *
 * `activityModelId` names the model row the typing ping wakes: any edit in
 * the box puts the GPU queues on standby so the answer starts at once (the
 * claim expires by itself after ~15 s of silence).
 */
export const useChatComposer = (activityModelId: () => string | null) => {
    const { t } = useTranslation();
    const transport = useChatTransport();
    const [input, setInput] = useState('');
    const [attachments, setAttachments] = useState<ChatAttachment[]>([]);
    const attachmentsRef = useRef<ChatAttachment[]>([]);
    const notice = useTimedNotice(4200);
    const [dragActive, setDragActive] = useState(false);
    // Recordings on their way to `/ai/chat/uploads`, and the polls that watch
    // the transcription each upload started, by attachment id.
    const uploadsRef = useRef(new Map<string, AbortController>());
    const pollsRef = useRef(new Map<string, number>());
    const textareaRef = useRef<HTMLTextAreaElement>(null);
    const fileInputRef = useRef<HTMLInputElement>(null);
    const lastActivityRef = useRef(0);

    useEffect(() => {
        attachmentsRef.current = attachments;
    }, [attachments]);

    useEffect(() => {
        const uploads = uploadsRef.current;
        const polls = pollsRef.current;
        return () => {
            attachmentsRef.current.forEach((attachment) => revokeAttachmentPreviewUrl(attachment.previewUrl));
            uploads.forEach((controller) => controller.abort());
            polls.forEach((timer) => window.clearTimeout(timer));
        };
    }, []);

    const patchAttachment = (id: string, update: Partial<ChatAttachment>) => {
        setAttachments((prev) => prev.map((attachment) => (attachment.id === id ? { ...attachment, ...update } : attachment)));
    };

    const stopUpload = (id: string) => {
        uploadsRef.current.get(id)?.abort();
        uploadsRef.current.delete(id);
        const poll = pollsRef.current.get(id);
        if (poll !== undefined) window.clearTimeout(poll);
        pollsRef.current.delete(id);
    };

    // The transcription an upload starts runs on the server while the user
    // types; the chip says when the words are ready. The poll ends when the
    // attachment leaves the composer (sent or removed): from then on the
    // turn itself reports on it (chat-media-input-2026-09-25.md 3-C).
    const pollTranscript = useEventCallback((id: string, uploadId: string) => {
        const here = () => attachmentsRef.current.some((attachment) => attachment.id === id);
        const tick = async () => {
            pollsRef.current.delete(id);
            if (!here()) return;
            const status = await transport.uploadStatus(uploadId).catch(() => null);
            if (!here()) return;
            if (status) {
                patchAttachment(id, { transcriptState: status.transcript, transcriptDetail: status.detail });
                if (status.transcript === 'ready' || status.transcript === 'failed' || status.transcript === 'none') return;
            }
            pollsRef.current.set(id, window.setTimeout(() => { void tick(); }, 3000));
        };
        pollsRef.current.set(id, window.setTimeout(() => { void tick(); }, 1500));
    });

    // A recording is streamed ahead of the message: it is too big for the
    // chat request's base64, and the upload is what starts its transcription.
    const startUpload = (id: string, file: File) => {
        const controller = new AbortController();
        uploadsRef.current.set(id, controller);
        void transport.uploadMedia(file, (fraction) => patchAttachment(id, { uploadProgress: fraction }), controller.signal)
            .then((uploaded) => {
                uploadsRef.current.delete(id);
                patchAttachment(id, {
                    uploadId: uploaded.upload_id,
                    uploadState: 'uploaded',
                    uploadProgress: 1,
                    mime: uploaded.mime || file.type,
                    duration: typeof uploaded.duration === 'number' ? uploaded.duration : undefined,
                    transcriptState: 'running',
                });
                pollTranscript(id, uploaded.upload_id);
            })
            .catch((error: unknown) => {
                uploadsRef.current.delete(id);
                if (isChatAbort(error)) return;
                setAttachments((prev) => prev.filter((attachment) => attachment.id !== id));
                notice.show(t('chat.attachments.uploadFailed', {
                    name: file.name,
                    error: isChatTransportError(error) ? error.message : String(error),
                }));
            });
    };

    const addFiles = useEventCallback(async (fileList: FileList | File[]) => {
        const files = Array.from(fileList);
        if (files.length === 0) return;
        const read = await readAttachmentFiles(files, attachmentsRef.current);
        if (read.attachments.length > 0) setAttachments((prev) => [...prev, ...read.attachments]);
        read.uploads.forEach(({ id, file }) => startUpload(id, file));
        if (read.refusals.length > 0) {
            notice.show(read.refusals.slice(0, 2).map(({ reason, name }) => t(`chat.attachments.${reason}`, { name })).join(' '));
        }
    });

    const removeAttachment = useEventCallback((id: string) => {
        stopUpload(id);
        setAttachments((prev) => {
            revokeAttachmentPreviewUrl(prev.find((attachment) => attachment.id === id)?.previewUrl);
            return prev.filter((attachment) => attachment.id !== id);
        });
    });

    /** Empty the tray (sent, or the conversation left); the text is the caller's. */
    const clearAttachments = useEventCallback(() => {
        attachmentsRef.current.forEach((attachment) => {
            revokeAttachmentPreviewUrl(attachment.previewUrl);
            stopUpload(attachment.id);
        });
        setAttachments([]);
        if (fileInputRef.current) fileInputRef.current.value = '';
    });

    /**
     * A message the conversation would not take, back in the box above
     * whatever was typed since, with its attachments; the transcriptions
     * still running are watched again.
     */
    const giveBack = useEventCallback((text: string, sent: ChatAttachment[]) => {
        setInput((current) => (current.trim() ? `${text}\n${current}` : text));
        setAttachments((current) => attachmentsBackInComposer(sent, current));
        sent.forEach((attachment) => {
            if (attachment.uploadId && attachment.transcriptState === 'running') pollTranscript(attachment.id, attachment.uploadId);
        });
    });

    /** Leaving the conversation: nothing written for it follows into the next. */
    const reset = useEventCallback(() => {
        clearAttachments();
        setInput('');
        notice.clear();
        setDragActive(false);
    });

    const focus = useEventCallback(() => {
        const textarea = textareaRef.current;
        if (!textarea) return;
        try {
            textarea.focus({ preventScroll: true });
        } catch {
            textarea.focus();
        }
    });

    /** A message taken back for editing: its text in the box, the caret at the end. */
    const editText = useEventCallback((text: string) => {
        setInput(text);
        window.requestAnimationFrame(() => {
            const textarea = textareaRef.current;
            if (!textarea) return;
            focus();
            const end = textarea.value.length;
            textarea.setSelectionRange(end, end);
        });
    });

    /** Words heard by the microphone, added to the box (and not sent). */
    const insertDictation = useEventCallback((words: string) => {
        setInput((current) => appendDictation(current, words));
        window.requestAnimationFrame(focus);
    });

    const onChange = useEventCallback((event: React.ChangeEvent<HTMLTextAreaElement>) => {
        setInput(event.target.value);
        const now = Date.now();
        if (now - lastActivityRef.current < 4000) return;
        lastActivityRef.current = now;
        void transport.reportActivity(activityModelId()).catch(() => {});
    });

    const onPaste = useEventCallback((event: React.ClipboardEvent<HTMLTextAreaElement>) => {
        const files = Array.from(event.clipboardData.files || []);
        if (files.length === 0) return;
        event.preventDefault();
        void addFiles(files);
    });

    const onFileInput = useEventCallback((event: React.ChangeEvent<HTMLInputElement>) => {
        if (event.target.files) void addFiles(event.target.files);
        event.target.value = '';
    });

    /** On the whole chat page: files dragged over it show the overlay, and dropped there are attached. */
    const dropHandlers = {
        onDragOver: useEventCallback((event: React.DragEvent<HTMLElement>) => {
            if (!Array.from(event.dataTransfer.types).includes('Files')) return;
            event.preventDefault();
            setDragActive(true);
        }),
        onDragLeave: useEventCallback((event: React.DragEvent<HTMLElement>) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDragActive(false);
        }),
        onDrop: useEventCallback((event: React.DragEvent<HTMLElement>) => {
            const files = Array.from(event.dataTransfer.files || []);
            if (files.length === 0) return;
            event.preventDefault();
            setDragActive(false);
            void addFiles(files);
        }),
    };

    return {
        input,
        attachments,
        attachmentNotice: notice.notice,
        showAttachmentNotice: notice.show,
        /** Attachments restored for an edit. */
        setAttachments,
        dragActive,
        textareaRef,
        fileInputRef,
        removeAttachment,
        clearAttachments,
        giveBack,
        reset,
        focus,
        editText,
        clearText: useEventCallback(() => setInput('')),
        insertDictation,
        /** Files taken in the page (the camera's picture), attached as if chosen. */
        attachFiles: addFiles,
        onChange,
        onPaste,
        onFileInput,
        dropHandlers,
    };
};

export type ChatComposerState = ReturnType<typeof useChatComposer>;
