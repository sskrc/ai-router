/**
 * Voice input without React (chat-media-input-2026-10-24.md, G1): which
 * recording format the browser makes, how long one may be, and where the
 * words go in the box. The server reads whichever container comes (ffmpeg),
 * so the first the browser supports is the one.
 */

/** The longest recording, as the server takes it. */
export const MAX_VOICE_SECONDS = 60;

/** Containers MediaRecorder may offer, best first (Opus where there is one). */
const CANDIDATE_TYPES = ['audio/webm;codecs=opus', 'audio/ogg;codecs=opus', 'audio/mp4', 'audio/webm'] as const;

/** The type to record with, or `undefined` to let the browser choose. */
export const pickRecordingType = (isSupported: (type: string) => boolean): string | undefined =>
    CANDIDATE_TYPES.find((type) => isSupported(type));

/** `m:ss` of whole seconds. */
export const formatClock = (seconds: number): string => {
    const whole = Math.max(0, Math.floor(seconds));
    return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
};

/**
 * `words` added to what is in the box: after it, on the same line, with a
 * space between unless one is there already. Nothing for empty words (a
 * recording of silence), so the box is not touched.
 */
export const appendDictation = (input: string, words: string): string => {
    const text = words.trim();
    if (!text) return input;
    if (!input || /\s$/.test(input)) return `${input}${text}`;
    return `${input} ${text}`;
};

/** What the recording is sent as: a file name by its container, for the server's log. */
export const recordingFileName = (mime: string): string => {
    if (mime.includes('ogg')) return 'voice.ogg';
    if (mime.includes('mp4')) return 'voice.m4a';
    return 'voice.webm';
};
