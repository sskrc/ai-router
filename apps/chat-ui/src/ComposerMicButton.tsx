import React from 'react';
import { useTranslation } from 'react-i18next';
import { Loader2, Mic } from 'lucide-react';
import { useMediaAvailability } from './useMediaAvailability';
import { formatClock } from './voiceRecording';
import { useVoiceInput, type VoiceFailure } from './useVoiceInput';
import styles from './ComposerMicButton.module.css';

interface ComposerMicButtonProps {
    /** The words heard, for the box (never sent). */
    onWords: (words: string) => void;
    /** Why nothing came of it, for the composer's notice. */
    onFailure: (message: string) => void;
}

/**
 * Hold to talk: the words land in the box and are not sent
 * (chat-media-input-2026-10-24.md, G1). Held with the pointer or with Space
 * or Enter on the focused button. While it records, the button says so and
 * counts the seconds; it is the always-visible mark of an open microphone.
 * Off, with the reason as its `title`, over plain HTTP or without a
 * recorder. Where the server has no whisper that answers, the composer does
 * not show it (ai-feature-availability-2026-10-27.md).
 */
const ComposerMicButton: React.FC<ComposerMicButtonProps> = ({ onWords, onFailure }) => {
    const { t } = useTranslation();
    const media = useMediaAvailability('microphone');
    const voice = useVoiceInput(onWords, (reason: VoiceFailure) => onFailure(t(`chat.voice.failures.${reason}`)));
    const blocked = media.reason;
    const recording = voice.state === 'recording';
    const transcribing = voice.state === 'transcribing';
    const label = recording ? t('chat.voice.recording') : transcribing ? t('chat.voice.transcribing') : t('chat.voice.hold');

    if (blocked) {
        return (
            <button type="button" className="chat-composer-icon" disabled aria-label={t('chat.voice.hold')} title={blocked}>
                <Mic size={20} />
            </button>
        );
    }
    return (
        <button
            type="button"
            className={`chat-composer-icon ${styles.mic}${recording ? ` ${styles.recording}` : ''}`}
            disabled={transcribing}
            aria-pressed={recording}
            aria-label={label}
            title={recording ? t('chat.voice.releaseToStop') : label}
            onPointerDown={(event) => {
                if (event.button !== 0) return;
                event.currentTarget.setPointerCapture(event.pointerId);
                void voice.start();
            }}
            onPointerUp={voice.stop}
            onPointerCancel={voice.stop}
            onKeyDown={(event) => {
                if ((event.key === ' ' || event.key === 'Enter') && !event.repeat) {
                    event.preventDefault();
                    void voice.start();
                }
            }}
            onKeyUp={(event) => {
                if (event.key === ' ' || event.key === 'Enter') voice.stop();
            }}
            onBlur={voice.stop}
            onContextMenu={(event) => event.preventDefault()}
        >
            {transcribing ? <Loader2 size={20} className={styles.spin} /> : <Mic size={20} />}
            {recording && <span className={styles.clock} role="status">{formatClock(voice.seconds)}</span>}
        </button>
    );
};

export default ComposerMicButton;
