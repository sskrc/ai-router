import { useEffect, useRef, useState } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import { randomUUID } from '@rag-system/ui-kit/utils/randomId';
import { captureFrameDataUrl } from './cameraCapture';
import type { ChatAttachment } from './chatTypes';

/** How often the shared picture's latest frame is taken. */
export const SHARE_FRAME_INTERVAL_MS = 2000;
/** A frame older than this is not sent: the source stopped giving them. */
const FRAME_MAX_AGE_MS = 10_000;

/** What is shown to the model: the camera, or the screen (a window, a tab, the whole screen). */
export type ShareSource = 'camera' | 'screen';

export type ShareFailure = 'denied' | 'failed';

const openSource = (source: ShareSource): Promise<MediaStream> => (source === 'screen'
    ? navigator.mediaDevices.getDisplayMedia({ video: { frameRate: { ideal: 5 } }, audio: false })
    : navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' }, width: { ideal: 1280 } }, audio: false }));

/**
 * Showing the camera or the screen to the model during a spoken conversation
 * (chat-media-input-2026-10-24.md H2, chat-voice-call-2026-10-24.md). While a
 * `source` is shared, every {@link SHARE_FRAME_INTERVAL_MS} its current frame
 * (shrunk, as the composer's camera shrinks a photo) replaces the one held.
 * Only the latest frame exists: nothing accumulates, nothing is stored, and
 * `takeFrame` hands it out as the attachment of the next request, which is
 * the only place it goes. Stopping (or leaving, or the browser's own "stop
 * sharing") closes the source and forgets the frame.
 *
 * The preview is a `<video>` the page shows (`setVideo` is its ref
 * callback; the element is state, so the source opens once it is on screen),
 * so what is shared is always visible.
 */
export const useLiveShare = (onFailure: (source: ShareSource, reason: ShareFailure) => void) => {
    const [source, setSource] = useState<ShareSource | null>(null);
    const [video, setVideo] = useState<HTMLVideoElement | null>(null);
    const frameRef = useRef<{ dataUrl: string; size: number; at: number } | null>(null);
    const failureRef = useRef(onFailure);
    useEffect(() => {
        failureRef.current = onFailure;
    }, [onFailure]);

    useEffect(() => {
        if (!source || !video) return undefined;
        let cancelled = false;
        let stream: MediaStream | null = null;
        let timer: number | null = null;
        openSource(source)
            .then((opened) => {
                if (cancelled) {
                    opened.getTracks().forEach((track) => track.stop());
                    return;
                }
                stream = opened;
                // The browser's own "stop sharing" ends the track.
                opened.getVideoTracks()[0]?.addEventListener('ended', () => setSource(null));
                video.srcObject = opened;
                void video.play().catch(() => undefined);
                timer = window.setInterval(() => {
                    const frame = captureFrameDataUrl(video);
                    if (frame) frameRef.current = { ...frame, at: Date.now() };
                }, SHARE_FRAME_INTERVAL_MS);
            })
            .catch((error: unknown) => {
                if (cancelled) return;
                const denied = error instanceof DOMException && error.name === 'NotAllowedError';
                // Closing the screen picker is a refusal too: it needs no notice.
                if (!(denied && source === 'screen')) failureRef.current(source, denied ? 'denied' : 'failed');
                setSource(null);
            });
        return () => {
            cancelled = true;
            if (timer !== null) window.clearInterval(timer);
            stream?.getTracks().forEach((track) => track.stop());
            frameRef.current = null;
        };
    }, [source, video]);

    /** The latest frame as the attachment of the request being sent, or none (off, or no fresh frame). */
    const takeFrame = useEventCallback((): ChatAttachment | null => {
        const frame = frameRef.current;
        if (!source || !frame || Date.now() - frame.at > FRAME_MAX_AGE_MS) return null;
        return {
            id: randomUUID(),
            kind: 'image',
            name: `${source}-live.jpg`,
            mime: 'image/jpeg',
            size: frame.size,
            dataUrl: frame.dataUrl,
            live: true,
        };
    });

    /** Share `next`, or stop with null; sharing the other source replaces the one shared. */
    return { source, share: setSource, setVideo, takeFrame };
};

export type LiveShare = ReturnType<typeof useLiveShare>;
