import { createVad, rmsOf, type Vad } from './voiceActivity';
import { pickRecordingType } from './voiceRecording';

/** How often the microphone's loudness is read. */
const FRAME_MS = 30;
/** While nobody speaks, the recording kept is started over this often (so it never grows). */
const IDLE_ROTATE_MS = 4000;
/** A stretch of speech shorter than this is a noise, not an utterance. */
const MIN_UTTERANCE_MS = 350;

export interface MicrophoneCallbacks {
    /** Speech began. */
    onStart(): void;
    /** The utterance ended: its recording, or `null` when it was too short to be one. */
    onEnd(recording: { blob: Blob; mime: string } | null): void;
}

/**
 * The open microphone of a spoken conversation (chat-media-input-2026-10-24.md,
 * G2): the browser's half, which the tests do not reach. It reads the
 * loudness every {@link FRAME_MS}, gives it to the voice activity detector
 * (`voiceActivity.ts`), and keeps one recording running that is cut at each
 * utterance: when the detector hears speech end, the recording so far (the
 * silence before it, the speech) is handed over and a new one starts. While
 * nobody speaks the recording is started over every few seconds and thrown
 * away. Nothing is kept past the hand-over, and `close` releases the device.
 *
 * The loudness read is a plain interval, not a frame callback, so a tab in the
 * background goes on listening.
 */
export class VoiceMicrophone {
    private stream: MediaStream | null = null;
    private context: AudioContext | null = null;
    private analyser: AnalyserNode | null = null;
    private timer: number | null = null;
    private recorder: MediaRecorder | null = null;
    private chunks: Blob[] = [];
    private recorderStartedAt = 0;
    private speechStartedAt: number | null = null;
    private readonly vad: Vad = createVad();
    private gate = 1;
    private samples = new Float32Array(1024);

    constructor(private readonly callbacks: MicrophoneCallbacks) {}

    /** Opens the device. Rejects when the user refuses it or there is none. */
    async open(): Promise<void> {
        const stream = await navigator.mediaDevices.getUserMedia({
            audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        });
        this.stream = stream;
        const context = new AudioContext();
        this.context = context;
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        this.samples = new Float32Array(analyser.fftSize);
        context.createMediaStreamSource(stream).connect(analyser);
        this.analyser = analyser;
        this.vad.reset();
        this.startRecorder();
        this.timer = window.setInterval(() => this.frame(), FRAME_MS);
    }

    /** What the detector asks of a frame: below 1, the speaker must be louder (the answer is playing). */
    setGate(gate: number): void {
        this.gate = gate;
    }

    close(): void {
        if (this.timer !== null) window.clearInterval(this.timer);
        this.timer = null;
        const recorder = this.recorder;
        this.recorder = null;
        if (recorder && recorder.state !== 'inactive') {
            recorder.onstop = null;
            recorder.stop();
        }
        this.chunks = [];
        this.stream?.getTracks().forEach((track) => track.stop());
        this.stream = null;
        void this.context?.close().catch(() => undefined);
        this.context = null;
        this.analyser = null;
        this.speechStartedAt = null;
    }

    private frame(): void {
        const analyser = this.analyser;
        if (!analyser) return;
        analyser.getFloatTimeDomainData(this.samples);
        const now = performance.now();
        const event = this.vad.push(rmsOf(this.samples) * this.gate, now);
        if (event?.type === 'start') {
            this.speechStartedAt = event.at;
            this.callbacks.onStart();
        } else if (event?.type === 'end') {
            this.finishUtterance(event.startedAt, event.at);
        } else if (this.speechStartedAt === null && now - this.recorderStartedAt > IDLE_ROTATE_MS) {
            this.rotateRecorder(null);
        }
    }

    private startRecorder(): void {
        const stream = this.stream;
        if (!stream) return;
        const type = pickRecordingType((candidate) => MediaRecorder.isTypeSupported(candidate));
        const recorder = type ? new MediaRecorder(stream, { mimeType: type }) : new MediaRecorder(stream);
        this.chunks = [];
        recorder.ondataavailable = (event) => {
            if (event.data.size > 0) this.chunks.push(event.data);
        };
        this.recorder = recorder;
        this.recorderStartedAt = performance.now();
        recorder.start();
    }

    /** Ends the recording running and starts a new one; `deliver` gets what was recorded. */
    private rotateRecorder(deliver: ((recording: { blob: Blob; mime: string }) => void) | null): void {
        const old = this.recorder;
        if (!old || old.state === 'inactive') {
            this.startRecorder();
            return;
        }
        const chunks = this.chunks;
        old.onstop = () => {
            const mime = old.mimeType || 'audio/webm';
            if (deliver) deliver({ blob: new Blob(chunks, { type: mime }), mime });
        };
        // The next one starts at once: the chunks of the old one are its own.
        this.chunks = [];
        old.ondataavailable = (event) => {
            if (event.data.size > 0) chunks.push(event.data);
        };
        old.stop();
        this.startRecorder();
    }

    private finishUtterance(startedAt: number, endedAt: number): void {
        this.speechStartedAt = null;
        if (endedAt - startedAt < MIN_UTTERANCE_MS) {
            this.rotateRecorder(null);
            this.callbacks.onEnd(null);
            return;
        }
        this.rotateRecorder((recording) => this.callbacks.onEnd(recording.blob.size > 0 ? recording : null));
    }
}
