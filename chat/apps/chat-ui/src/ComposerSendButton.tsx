import React from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowUp, AudioLines, Square } from 'lucide-react';
import { useMediaAvailability } from './useMediaAvailability';
import type { VoiceConversation } from './useVoiceConversation';

interface ComposerSendButtonProps {
    /** A turn is answering: the button stops it. */
    loading: boolean;
    /** The box has text or attachments: the button sends them. */
    hasContent: boolean;
    onSend: () => void;
    /** The spoken conversation the empty box's button opens. */
    conversation: VoiceConversation;
    /** The server can transcribe and read aloud (`voice_input` and `speech_output` of what `fetchStatus` answers). */
    serverReady: boolean;
}

/**
 * The round button at the end of the box: stop while a turn answers, send
 * when the box has something, and otherwise the way into the spoken
 * conversation (chat-voice-call-2026-10-24.md). Where the server cannot hold
 * that conversation (no whisper or no speech engine that answers, or no
 * voice), the empty box's button is the send button, off: nothing tells of
 * a conversation there is not (ai-feature-availability-2026-10-27.md). Over
 * plain HTTP or without a recorder, which the user can change, it is the
 * conversation's button, off, with the reason as its `title`.
 */
const ComposerSendButton: React.FC<ComposerSendButtonProps> = ({ loading, hasContent, onSend, conversation, serverReady }) => {
    const { t } = useTranslation();
    const media = useMediaAvailability('microphone');
    if (loading || hasContent || !serverReady || !conversation.speechReady) {
        return (
            <button
                type="button"
                className={`chat-send-button${loading ? ' is-stop' : ''}`}
                onClick={onSend}
                disabled={!loading && !hasContent}
                aria-label={loading ? t('chat.stop') : t('chat.send')}
            >
                {loading ? <Square size={16} fill="currentColor" /> : <ArrowUp size={18} />}
            </button>
        );
    }
    const reason = media.reason;
    const label = t('chat.voiceChat.start');
    return (
        <button
            type="button"
            className="chat-send-button"
            onClick={conversation.toggle}
            disabled={reason !== null}
            aria-label={label}
            title={reason ?? t('chat.voiceChat.onHint')}
        >
            <AudioLines size={18} aria-hidden="true" />
        </button>
    );
};

export default ComposerSendButton;
