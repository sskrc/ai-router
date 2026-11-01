import type { SpeechEngine } from './speechEngine';
import type { AudioPlayer } from './audioPlayer';

/**
 * Where speech comes from: the engine that says what it can do, and the one
 * player that plays what it makes. RAG-System's own is `ragSpeech`; the chat
 * is handed the one of its `ChatTransport` (ai-router-2026-11-01.md F3).
 */
export interface SpeechSource {
    fetchEngine(signal?: AbortSignal): Promise<SpeechEngine>;
    player: AudioPlayer;
}
