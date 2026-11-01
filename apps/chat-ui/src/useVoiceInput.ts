import { useEffect, useRef, useState } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import { chatErrorStatus, useChatTransport } from './chatTransport';
import { MAX_VOICE_SECONDS, pickRecordingType, recordingFileName } from './voiceRecording';

export type VoiceState = 'idle' | 'recording' | 'transcribing';

/** A recording shorter than this is a mis-press, not speech. */
const MIN_RECORDING_MS = 300;

export type VoiceFailure = 'denied' | 'failed' | 'busy' | 'tooLong' | 'unavailable';

/**
 * Hold-to-talk (chat-media-input-2026-10-24.md, G1): `start` opens the
 * microphone and records, `stop` ends the recording and sends it, and the
 * words go to `onWords`. Nothing is kept: the audio lives in memory until it
 * is sent, the microphone is released at once, and leaving the page (or the
 * component) drops what is being recorded.
 *
 * While `recording`, `seconds` counts up for the visible mark; at the
 * server's limit the recording stops by itself.
 */
export const useVoiceInput = (onWords: (words: string) => void, onFailure: (reason: VoiceFailure) => void) => {
    const transport = useChatTransport();
    const [state, setState] = useState<VoiceState>('idle');
    const [seconds, setSeconds] = useState(0);
    const recorderRef = useRef<MediaRecorder | null>(null);
    const streamRef = useRef<MediaStream | null>(null);
    const chunksRef = useRef<Blob[]>([]);
    const startedAtRef = useRef(0);
    const timerRef = useRef<number | null>(null);
    const abortRef = useRef<AbortController | null>(null);
    // A release that came before the microphone was open ends the recording once it is.
    const releasedEarlyRef = useRef(false);
    const discardRef = useRef(false);

    const releaseMicrophone = useEventCallback(() => {
        streamRef.current?.getTracks().forEach((track) => track.stop());
        streamRef.current = null;
        if (timerRef.current !== null) window.clearInterval(timerRef.current);
        timerRef.current = null;
    });

    const send = useEventCallback(async (blob: Blob, mime: string) => {
        setState('transcribing');
        const controller = new AbortController();
        abortRef.current = controller;
        try {
            const words = await transport.transcribe(blob, recordingFileName(mime), controller.signal);
            if (!controller.signal.aborted) onWords(words.text);
        } catch (error) {
            if (controller.signal.aborted) return;
            const status = chatErrorStatus(error);
            onFailure(status === 429 ? 'busy' : status === 422 ? 'tooLong' : status === 503 ? 'unavailable' : 'failed');
        } finally {
            abortRef.current = null;
            setState('idle');
        }
    });

    const stop = useEventCallback(() => {
        const recorder = recorderRef.current;
        if (!recorder) {
            // Released before the microphone opened.
            releasedEarlyRef.current = true;
            return;
        }
        if (recorder.state !== 'inactive') recorder.stop();
    });

    const start = useEventCallback(async () => {
        if (state !== 'idle' || recorderRef.current) return;
        releasedEarlyRef.current = false;
        discardRef.current = false;
        let stream: MediaStream;
        try {
            stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
        } catch {
            onFailure('denied');
            return;
        }
        streamRef.current = stream;
        const type = pickRecordingType((candidate) => MediaRecorder.isTypeSupported(candidate));
        let recorder: MediaRecorder;
        try {
            recorder = type ? new MediaRecorder(stream, { mimeType: type }) : new MediaRecorder(stream);
        } catch {
            releaseMicrophone();
            onFailure('failed');
            return;
        }
        chunksRef.current = [];
        recorder.ondataavailable = (event) => {
            if (event.data.size > 0) chunksRef.current.push(event.data);
        };
        recorder.onstop = () => {
            const elapsed = Date.now() - startedAtRef.current;
            const mime = recorder.mimeType || type || 'audio/webm';
            const blob = new Blob(chunksRef.current, { type: mime });
            chunksRef.current = [];
            recorderRef.current = null;
            releaseMicrophone();
            if (discardRef.current || elapsed < MIN_RECORDING_MS || blob.size === 0) {
                setState('idle');
                return;
            }
            void send(blob, mime);
        };
        recorderRef.current = recorder;
        startedAtRef.current = Date.now();
        setSeconds(0);
        setState('recording');
        recorder.start();
        timerRef.current = window.setInterval(() => {
            const elapsed = (Date.now() - startedAtRef.current) / 1000;
            setSeconds(elapsed);
            if (elapsed >= MAX_VOICE_SECONDS) stop();
        }, 250);
        if (releasedEarlyRef.current) stop();
    });

    // Leaving drops the recording and the request: nothing is sent for a box that is gone.
    useEffect(() => () => {
        discardRef.current = true;
        abortRef.current?.abort();
        const recorder = recorderRef.current;
        if (recorder && recorder.state !== 'inactive') recorder.stop();
        releaseMicrophone();
    }, [releaseMicrophone]);

    return { state, seconds, start, stop };
};
