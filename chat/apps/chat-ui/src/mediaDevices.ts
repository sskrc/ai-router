/**
 * Whether this page may ask for the microphone, the camera and the screen,
 * and the reason when it may not (chat-media-input-2026-10-24.md).
 *
 * `getUserMedia` exists only in a secure context (HTTPS or localhost); the
 * dev server and any install behind plain HTTP are not one, and the call is
 * simply undefined there. The buttons stay in place but off, with the reason
 * in their `title`, instead of failing on the first press.
 *
 * Pure: the page's facts come in as a parameter, so a test needs no browser.
 */

export interface MediaFacts {
    isSecureContext: boolean;
    hasGetUserMedia: boolean;
    /** Phones' browsers have no screen capture. */
    hasGetDisplayMedia: boolean;
    hasMediaRecorder: boolean;
}

export type MediaBlocker = 'insecure' | 'unsupported';

export type MediaDevice = 'microphone' | 'camera' | 'screen';

/** Why `device` cannot be used on a page with `facts`, or `null` when it can. */
export const mediaBlocker = (facts: MediaFacts, device: MediaDevice): MediaBlocker | null => {
    if (!facts.isSecureContext) return 'insecure';
    if (device === 'screen') return facts.hasGetDisplayMedia ? null : 'unsupported';
    if (!facts.hasGetUserMedia) return 'unsupported';
    // Voice input records with MediaRecorder; the camera takes a frame from the stream.
    if (device === 'microphone' && !facts.hasMediaRecorder) return 'unsupported';
    return null;
};

/** The current page's facts. */
export const pageMediaFacts = (): MediaFacts => ({
    isSecureContext: typeof window !== 'undefined' && window.isSecureContext === true,
    hasGetUserMedia: typeof navigator !== 'undefined' && typeof navigator.mediaDevices?.getUserMedia === 'function',
    hasGetDisplayMedia: typeof navigator !== 'undefined' && typeof navigator.mediaDevices?.getDisplayMedia === 'function',
    hasMediaRecorder: typeof MediaRecorder !== 'undefined',
});
