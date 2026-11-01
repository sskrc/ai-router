import React, { memo } from 'react';
import { useTranslation } from 'react-i18next';
import { motion } from 'framer-motion';
import { useChatHost } from './chatHost';
import { Bot, Copy, Crown, Loader2, Pencil, User } from 'lucide-react';
import GrowiMarkdownPreview from '@rag-system/ui-kit/markdown/GrowiMarkdownPreview';
import { formatSize } from '@rag-system/ui-kit/utils/fileUtils';
import { useChatPictures } from './chatImagePolicy';
import type { ChatAttachment, Message, PresentedFileItem, ToolTraceItem } from './chatTypes';
import {
    attachmentsToShow,
    messageHasTimelineActivity,
} from './chatMessages';
import { downloadStageLabel } from './chatStreamEvents';
import type { JobRow } from './useJobRows';
import MessageAttachments from './MessageAttachments';
import ToolTraceView, { TodoList } from './ToolTraceView';
import type { QuestionAnswer } from './operationFollowUp';
import { StoredThinking } from './ThinkingPanel';
import styles from './ChatMessage.module.css';

type PendingOperation = NonNullable<ToolTraceItem['pending_operation']>;

interface ChatMessageProps {
    message: Message;
    /** Where the message sits in the thread: editing a message cuts the thread there. */
    index: number;
    isMobile: boolean;
    /**
     * The row that answered, named under the answer: given only where the
     * conversation is on a bundle (`answeringRowLabel`).
     */
    answeredBy?: string;
    jobRows: { rowFor: (jobId: string) => JobRow };
    onExecuteOperation: (operation: PendingOperation) => Promise<void>;
    onRejectOperation: (operation: PendingOperation) => void;
    onAnswerQuestion: (operation: PendingOperation, answers: QuestionAnswer[]) => void;
    onAllowKindAlways: (kind: string) => void;
    onOpenVideoAt: (uuid: string, seconds: number) => void;
    onOpenPreview: (file: PresentedFileItem, siblings: PresentedFileItem[]) => void;
    onOpenInExplorer: (file: PresentedFileItem) => void;
    /** A score attached or made (`.abc`), opened in the score viewer. */
    onOpenScore: (attachment: ChatAttachment) => void;
    onCopy: (message: Message) => void;
    onEdit: (index: number, message: Message) => void;
    /** A stored message's folded part, fetched when it is opened (its row key). */
    onLoadDetails: (rowKey: string, part: 'thinking' | 'trace') => Promise<void>;
    /** Deletes the words a camera frame left in a message (its row key); absent while a turn is being read. */
    onDeleteCameraWords?: (rowKey: string, attachmentId: string) => Promise<void>;
}

/** What an answer that has drawn nothing yet is waiting on. */
const StreamingStatus: React.FC<{ message: Message }> = ({ message }) => {
    const { t } = useTranslation();
    const label = message.statusStage === 'transcribing'
        ? `${t('chat.stageTranscribing')}${message.statusDetail ? ` — ${message.statusDetail}` : ''}`
        : message.statusStage === 'queue_wait'
            ? t('chat.stageQueueWait')
            : message.statusStage === 'slot_wait'
                ? t('chat.stageSlotWait', { ahead: message.statusAhead ?? 0 })
                : message.statusStage === 'model_downloading'
                    ? downloadStageLabel(message.statusProgress, t('chat.stageModelDownloading'), formatSize)
                    : message.statusStage === 'model_loading'
                        ? t('chat.stageModelLoading')
                        : t('chat.thinking.label');
    return <div className={styles.streamingStatus}>{label}</div>;
};

/**
 * One message of the thread: the avatar, then the message. The user's words
 * are a bubble with its copy and edit buttons under it; an answer (its
 * thinking, checklist, tool trace, text and files) is not in a bubble, and
 * takes the row's width beside its avatar.
 *
 * The thread keys each row by `message.rowKey`, so the panels opened in a
 * row stay with that message; only the message being answered changes while
 * a turn streams, and the other rows are not drawn again.
 */
const ChatMessage: React.FC<ChatMessageProps> = ({
    message,
    index,
    isMobile,
    answeredBy,
    jobRows,
    onExecuteOperation,
    onRejectOperation,
    onAnswerQuestion,
    onAllowKindAlways,
    onOpenVideoAt,
    onOpenPreview,
    onOpenInExplorer,
    onOpenScore,
    onCopy,
    onEdit,
    onLoadDetails,
    onDeleteCameraWords,
}) => {
    const { t } = useTranslation();
    const { user, PresentedFiles } = useChatHost();
    const pictures = useChatPictures();
    const assistant = message.role === 'assistant';
    const attachments = attachmentsToShow(message);
    return (
        <motion.div
            className={`${styles.messageRow} ${assistant ? styles.messageRowAssistant : styles.messageRowUser}`}
            data-row-key={message.rowKey}
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
        >
            <div className={`${styles.messageAvatar} ${assistant ? styles.messageAvatarAssistant : (user?.is_admin ? styles.messageAvatarAdmin : styles.messageAvatarUser)}`}>
                {assistant
                    ? (message.isStreaming ? <Loader2 size={16} className="animate-spin" /> : <Bot size={16} />)
                    : (user?.is_admin ? <Crown size={isMobile ? 14 : 16} /> : <User size={isMobile ? 14 : 16} />)}
            </div>
            <div className={assistant ? styles.answerColumn : styles.bubbleColumn}>
                <div className={`markdown-content ${assistant ? styles.answer : styles.messageBubble}`}>
                    {/* The user's files come before their words; what an answer
                        carries that no tool line drew (a file a job filed on the
                        message) comes after the work, before the answer. */}
                    {attachments && !assistant && (
                        <MessageAttachments
                            items={attachments}
                            onOpenScore={onOpenScore}
                            onDeleteCameraWords={onDeleteCameraWords ? (id) => onDeleteCameraWords(message.rowKey ?? '', id) : undefined}
                        />
                    )}
                    {assistant && (
                        <StoredThinking message={message} onLoad={() => onLoadDetails(message.rowKey ?? '', 'thinking')} />
                    )}
                    {assistant && <TodoList message={message} />}
                    {assistant && message.toolTrace && message.toolTrace.length > 0 && (
                        <ToolTraceView
                            traces={message.toolTrace}
                            isMobile={isMobile}
                            jobRows={jobRows}
                            onExecuteOperation={onExecuteOperation}
                            onRejectOperation={onRejectOperation}
                            onAnswerQuestion={onAnswerQuestion}
                            onAllowKindAlways={onAllowKindAlways}
                            onOpenVideoAt={onOpenVideoAt}
                            onOpenScore={onOpenScore}
                            onLoadWhole={message.storedId ? () => onLoadDetails(message.rowKey ?? '', 'trace') : undefined}
                            live={message.isStreaming}
                        />
                    )}
                    {attachments && assistant && <MessageAttachments items={attachments} onOpenScore={onOpenScore} />}
                    <GrowiMarkdownPreview content={message.content} normalizeMathDelimiters zoomableMedia allowImageSrc={pictures.mayLoad} />
                    {assistant && (
                        <PresentedFiles
                            items={message.presentedFiles || []}
                            onOpenPreview={onOpenPreview}
                            onOpenInExplorer={onOpenInExplorer}
                        />
                    )}
                    {assistant && message.isStreaming && !messageHasTimelineActivity(message) && <StreamingStatus message={message} />}
                </div>

                {assistant && answeredBy && (
                    <div className={styles.answeredBy} title={t('chat.answeredBy', { row: answeredBy })}>
                        <span className="ui-text-ellipsis">{t('chat.answeredBy', { row: answeredBy })}</span>
                    </div>
                )}

                {!assistant && (
                    <div className={styles.userMessageActions}>
                        <button
                            type="button"
                            onClick={() => onCopy(message)}
                            aria-label={t('chat.copyMessage')}
                            title={t('chat.copyMessage')}
                            className="chat-message-action"
                        >
                            <Copy size={14} />
                        </button>
                        <button
                            type="button"
                            onClick={() => onEdit(index, message)}
                            aria-label={t('chat.editMessage')}
                            title={t('chat.editMessage')}
                            className="chat-message-action"
                        >
                            <Pencil size={14} />
                        </button>
                    </div>
                )}
            </div>
        </motion.div>
    );
};

export default memo(ChatMessage);
