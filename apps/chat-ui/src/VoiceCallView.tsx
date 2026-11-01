import React from 'react';
import { useTranslation } from 'react-i18next';
import { MonitorUp, PhoneOff, Video } from 'lucide-react';
import { useMediaAvailability } from './useMediaAvailability';
import { speakable } from '@rag-system/ui-kit/speech/speechText';
import type { ChatModelOption, Message, ThinkingChoice } from './chatTypes';
import type { LiveShare, ShareSource } from './useLiveShare';
import { SHARE_FRAME_INTERVAL_MS } from './useLiveShare';
import type { VoiceConversation } from './useVoiceConversation';
import ChatModelMenu from './ChatModelMenu';
import { ComposerBar, ComposerFrame, ComposerNotice, ComposerShell, ComposerSpacer } from './ComposerFrame';
import SelectMenu from '@rag-system/ui-kit/components/SelectMenu';
import styles from './VoiceCallView.module.css';

interface VoiceCallViewProps {
    conversation: VoiceConversation;
    /** The camera or the screen shown to the model while the conversation is on. */
    liveShare: LiveShare;
    /** A turn is answering: what the model menu picks goes with the next message, as in the box. */
    loading: boolean;
    models: ChatModelOption[];
    activeModel: ChatModelOption | undefined;
    onSelectModel: (id: string) => void;
    /** The conversation's own thinking steps (`useChatAgentSettings`: "off" when it opens). */
    thinking: ThinkingChoice;
    /** The conversation on screen: its last line is the caption. */
    messages: readonly Message[];
    /** Why the last thing did not work (the microphone, the camera, the words). */
    notice: string | null;
}

/** The last line of the conversation as the screen shows it: the answer as it is read, or the words that were sent. */
const captionOf = (messages: readonly Message[]): { text: string; mine: boolean } | null => {
    const last = messages[messages.length - 1];
    if (!last) return null;
    const text = (last.role === 'assistant' ? speakable(last.content ?? '') : last.content ?? '').trim();
    return text ? { text, mine: last.role === 'user' } : null;
};

/**
 * The spoken conversation (chat-voice-call-2026-10-24.md). It takes the
 * place of the thread while it is on, in the chat's own colours: a glow in
 * the accent's gradient that moves with the phase, and the last line as a
 * caption. The box keeps its place and shape, its text row saying what is
 * going on now (the microphone is open all the time, and the screen says so
 * as long as it is), and its bar holding the camera and screen switches, the
 * voice the answers are read in, the model and thinking menu, and, where the
 * send button that opened it was, the end. Only what the user shares is
 * shown, so when the camera or the screen is on it fills the stage.
 */
const VoiceCallView: React.FC<VoiceCallViewProps> = ({
    conversation,
    liveShare,
    loading,
    models,
    activeModel,
    onSelectModel,
    thinking,
    messages,
    notice,
}) => {
    const { t } = useTranslation();
    const camera = useMediaAvailability('camera');
    const screen = useMediaAvailability('screen');
    // Apart, or the ref callback makes the whole share a ref to the compiler.
    const { source, share, setVideo } = liveShare;
    const sharing = source !== null;
    const hint = t('chat.liveShare.hint', { seconds: SHARE_FRAME_INTERVAL_MS / 1000 });
    const shareChip = (kind: ShareSource, available: { available: boolean; reason: string | null }, icon: React.ReactNode) => {
        const on = source === kind;
        return (
            <button
                type="button"
                className={`chat-mode-chip${on ? ' is-on' : ''}`}
                onClick={() => share(on ? null : kind)}
                disabled={!on && !available.available}
                aria-pressed={on}
                title={!on && available.reason ? available.reason : hint}
            >
                {icon}
                <span>{t(`chat.liveShare.${kind}`)}</span>
            </button>
        );
    };
    const caption = captionOf(messages);
    const phase = conversation.phase;
    const endLabel = t('chat.voiceChat.end');

    return (
        <section className={styles.call} aria-label={t('chat.voiceChat.title')}>
            <div className={styles.stage} data-sharing={sharing ? 'on' : 'off'}>
                {source && (
                    <>
                        <video
                            ref={setVideo}
                            className={styles.picture}
                            data-source={source}
                            playsInline
                            muted
                            aria-label={t(`chat.liveShare.preview.${source}`)}
                        />
                        <span className={styles.live} role="status">
                            <span className={styles.liveDot} aria-hidden="true" />
                            {t(`chat.liveShare.live.${source}`)}
                        </span>
                    </>
                )}
                <div className={styles.presence}>
                    <div className={styles.orb} data-phase={phase} aria-hidden="true" />
                    {caption && (
                        <p className={`${styles.caption}${caption.mine ? ` ${styles.captionMine}` : ''}`}>{caption.text}</p>
                    )}
                </div>
            </div>

            <ComposerFrame>
                <ComposerShell>
                    <p className={styles.phase} role="status">
                        {phase === 'off' ? null : t(`chat.voiceChat.phases.${phase}`)}
                    </p>
                    <ComposerBar>
                        {shareChip('camera', camera, <Video size={14} aria-hidden="true" />)}
                        {shareChip('screen', screen, <MonitorUp size={14} aria-hidden="true" />)}
                        {conversation.voices.length > 1 && conversation.voice && (
                            <div className={styles.voice}>
                                <SelectMenu
                                    compact
                                    value={conversation.voice}
                                    options={conversation.voices.map((voice) => ({ value: voice.id, label: voice.name }))}
                                    ariaLabel={t('chat.voiceChat.voice')}
                                    onChange={conversation.selectVoice}
                                />
                            </div>
                        )}
                        <ComposerSpacer />
                        <ChatModelMenu
                            models={models}
                            active={activeModel}
                            answering={loading}
                            onSelect={onSelectModel}
                            thinking={thinking}
                        />
                        <button
                            type="button"
                            className="chat-send-button is-stop"
                            onClick={conversation.toggle}
                            aria-label={endLabel}
                            title={t('chat.voiceChat.offHint')}
                        >
                            <PhoneOff size={16} aria-hidden="true" />
                        </button>
                    </ComposerBar>
                </ComposerShell>
                {notice && <ComposerNotice>{notice}</ComposerNotice>}
            </ComposerFrame>
        </section>
    );
};

export default VoiceCallView;
