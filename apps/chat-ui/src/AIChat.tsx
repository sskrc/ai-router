import React, { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { MessageBoundary } from './MessageBoundary';
import { useIsCompact } from '@rag-system/ui-kit/hooks/useIsCompact';
import useTimedNotice from './useTimedNotice';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import { copyTextToClipboard } from '@rag-system/ui-kit/utils/clipboard';
import type { Message } from './chatTypes';
import { mediaKindOfAttachment, restoreAttachmentsForEditing } from './chatAttachments';
import { fetchAttachmentDataUrl, fetchAttachmentText } from './chatSessionsApi';
import { useChatTransport } from './chatTransport';
import ChatSessionList from './ChatSessionList';
import ChatHeader from './ChatHeader';
import ChatMessage from './ChatMessage';
import ChatThreadView from './ChatThreadView';
import ChatComposer from './ChatComposer';
import VoiceCallView from './VoiceCallView';
import ChatScoreDialog from './ChatScoreDialog';
import { useChatSessions } from './useChatSessions';
import { useJobRows } from './useJobRows';
import { useChatJobs } from './useChatJobs';
import { useChatFilePreview } from './useChatFilePreview';
import { useChatAgentSettings } from './useChatAgentSettings';
import { useChatComposer } from './useChatComposer';
import { useChatThread } from './useChatThread';
import { useLiveShare } from './useLiveShare';
import { useVoiceConversation } from './useVoiceConversation';
import { useOperationApprovals } from './useOperationApprovals';
import { presentedThumbnailInos } from './presentedThumbnails';
import { answeringRowLabel } from './chatModels';
import { useChatHost } from './chatHost';
import './chatTheme.skin.css';
import './AIChat.skin.css';
import styles from './AIChat.module.css';

interface ChatInterfaceProps {
    onMenuClick?: () => void;
    selectedFileUuid?: string;
    autoFocus?: boolean;
    /** The editor's Ctrl+L panel: the conversation list is a closed drawer at every width. */
    embedded?: boolean;
}

/**
 * The AI chat: the conversation list, the thread and the composer. Mounted
 * twice — as its tab, and as the file preview's Ctrl+L panel — and each
 * mount reads its own turns. What it needs of the app around it (the file
 * viewer, the folder picker, who is signed in, the jobs) comes from the
 * `ChatHost` it is mounted in (chatHost.ts).
 */
const ChatInterface: React.FC<ChatInterfaceProps> = ({ onMenuClick, selectedFileUuid, autoFocus, embedded }) => {
    const { t } = useTranslation();
    const host = useChatHost();
    const transport = useChatTransport();
    // Icon sizes and the labels that drop off the session buttons. Same
    // condition the stylesheet uses, so a short screen gets the compact
    // answer too.
    const isMobile = useIsCompact();
    // The side panel is always narrow: it takes the compact header at any window width.
    const compactHeader = isMobile || Boolean(embedded);
    // The conversation list. Both mounts of the chat share the *last opened*
    // conversation rather than one hidden global one
    // (ai-chat-session-storage-2026-09-23.md).
    const sessions = useChatSessions(true);
    const [sessionsDrawerOpen, setSessionsDrawerOpen] = useState(false);
    const jobs = useChatJobs();
    // Job rows keep their last state after the transfer widget lets a job
    // go (PA-287).
    const jobRows = useJobRows();
    const filePreview = useChatFilePreview();
    const composerNotice = useTimedNotice(7000);
    const agent = useChatAgentSettings(sessions.activeId, sessions.setModel);
    const composer = useChatComposer();
    const thread = useChatThread({ sessions, agent, jobs, jobRows, selectedFileUuid, notify: composerNotice.show });
    const approvals = useOperationApprovals(thread, jobs);
    const thumbnailInos = useMemo(() => presentedThumbnailInos(thread.messages), [thread.messages]);
    // The camera or the screen shown during the spoken conversation: its
    // latest frame rides with the next spoken message, and nowhere else.
    const liveShare = useLiveShare((source, reason) => composerNotice.show(
        source === 'screen' ? t('chat.liveShare.screenFailed') : t(`chat.camera.failures.${reason}`),
    ));
    const voiceConversation = useVoiceConversation({
        messages: thread.messages,
        loading: thread.loading,
        sendText: (text) => {
            const frame = liveShare.takeFrame();
            void thread.send({ text, attachments: frame ? [frame] : [], onRefused: () => composerNotice.show(t('chat.errors.turnInProgress')) });
        },
        stopTurn: thread.stop,
        onFailure: (reason) => composerNotice.show(t(`chat.voice.failures.${reason}`)),
    });
    const inCall = voiceConversation.phase !== 'off';
    // The camera and the screen are shown only during the conversation.
    if (!inCall && liveShare.source) liveShare.share(null);
    // The conversation thinks as it was told to during it ("off" when it opens).
    if (inCall !== agent.spokenConversation) agent.setSpokenConversation(inCall);

    const togglePermissionMode = () => {
        if (agent.togglePermissionMode()) composerNotice.clear();
        else composerNotice.show(t('chat.permission.disabled'));
    };

    /** The send button and Enter: send what is in the box, or stop the answer while one is coming. */
    const sendFromComposer = () => {
        if (thread.isAnswering()) {
            thread.stop();
            return;
        }
        const text = composer.input;
        const attachments = composer.attachments;
        if (attachments.some((attachment) => attachment.uploadState === 'uploading')) {
            composerNotice.show(t('chat.attachments.uploadPending'));
            return;
        }
        void thread.send({
            text,
            attachments,
            onStart: () => {
                composer.clearText();
                composer.clearAttachments();
            },
            onRefused: () => {
                composer.giveBack(text, attachments);
                composerNotice.show(t('chat.errors.turnInProgress'));
            },
        });
    };

    /** Everything this mount holds about the conversation it is leaving. */
    const leaveConversation = () => {
        thread.leave();
        composer.reset();
        filePreview.reset();
    };

    /**
     * Open a new conversation. This used to be "clear the chat", which was
     * the only way to start a second topic and threw the first one away.
     */
    const handleNewConversation = () => {
        leaveConversation();
        setSessionsDrawerOpen(false);
        void sessions.startNew(agent.current().modelId);
    };

    /** Throw away a conversation; the list has already asked the user. */
    const handleDeleteConversation = (target: string) => {
        if (target === sessions.activeId) leaveConversation();
        void sessions.remove(target);
    };

    const handleSelectConversation = (id: string) => {
        setSessionsDrawerOpen(false);
        if (id === sessions.activeId) return;
        leaveConversation();
        sessions.select(id);
    };

    // Stable for the rows: a row is drawn again only when its own message changes.
    const copyMessage = useEventCallback((message: Message) => {
        void copyTextToClipboard(message.content || '').then((copied) => {
            if (!copied) console.warn('Failed to copy chat message content');
        });
    });

    /** Take a message back into the box: the thread is cut there, and its attachments come back. */
    const editMessage = useEventCallback((messageIndex: number, message: Message) => {
        if (message.role !== 'user') return;
        const view = thread.view();
        composer.clearAttachments();
        // An attachment that came back with the conversation has a URL but no
        // bytes; the composer needs the bytes, so they are fetched back —
        // before the truncate, which deletes them on the server.
        const media = (message.attachments || []).filter((attachment) => mediaKindOfAttachment(attachment));
        if (media.length > 0) {
            composer.showAttachmentNotice(t('chat.attachments.mediaNotRestored', { name: media.map((item) => item.name).join(', ') }));
        }
        const restoring = restoreAttachmentsForEditing(message.attachments || [], {
            text: (id) => fetchAttachmentText(transport, id),
            dataUrl: (id, mime) => fetchAttachmentDataUrl(transport, id, mime),
        }).then((usable) => {
            if (usable.length > 0 && thread.isShowing(view)) composer.setAttachments(usable);
        });
        thread.truncateFrom(messageIndex, message, restoring);
        composer.editText(message.content || '');
    });

    // The header shows this instead of the page name below COMPACT. Same
    // fallback the session list uses for a conversation with no title yet.
    const activeSessionTitle =
        sessions.sessions.find((session) => session.id === sessions.activeId)?.title?.trim()
        || t('chat.sessions.untitled');

    return (
        <div
            className={`animate-fade ${styles.chatPage}`}
            {...composer.dropHandlers}
        >
            <ChatHeader
                onMenuClick={onMenuClick}
                sessionTitle={activeSessionTitle}
                onOpenSessions={() => setSessionsDrawerOpen(true)}
                onNewConversation={handleNewConversation}
                compact={compactHeader}
                embedded={embedded}
                guide={{ tools: agent.tools, modelChoice: agent.models.length >= 2 }}
            />

            <div className={`${styles.withSessions}${embedded ? ` ${styles.withSessionsEmbedded}` : ''}`}>
            <ChatSessionList
                sessions={sessions.sessions}
                activeId={sessions.activeId}
                open={sessionsDrawerOpen}
                alwaysDrawer={embedded}
                onClose={() => setSessionsDrawerOpen(false)}
                onSelect={handleSelectConversation}
                onNew={handleNewConversation}
                onRename={(id, title) => void sessions.rename(id, title)}
                onTogglePin={(id, pinned) => void sessions.setPinned(id, pinned)}
                onDelete={handleDeleteConversation}
            />
            <div className={`glass ${styles.conversationPanel}`}>
                {composer.dragActive && (
                    <div
                        className={styles.dropOverlay}
                    >
                        {t('chat.attachments.dropHint')}
                    </div>
                )}
                {inCall ? (
                    <VoiceCallView
                        conversation={voiceConversation}
                        liveShare={liveShare}
                        loading={thread.loading}
                        models={agent.models}
                        activeModel={agent.activeModel}
                        onSelectModel={agent.selectModel}
                        thinking={agent.thinking}
                        messages={thread.messages}
                        notice={composerNotice.notice}
                    />
                ) : (
                    <>
                        <ChatThreadView messages={thread.messages} older={{ has: thread.hasOlder, load: thread.loadOlder }}>
                            {thread.messages.map((msg, i) => (
                                <MessageBoundary key={msg.rowKey ?? i}>
                                <ChatMessage
                                    message={msg}
                                    index={i}
                                    isMobile={isMobile}
                                    answeredBy={answeringRowLabel(agent.models, agent.activeModel, msg.rowId)}
                                    jobRows={jobRows}
                                    onExecuteOperation={approvals.execute}
                                    onRejectOperation={approvals.reject}
                                    onAnswerQuestion={approvals.answer}
                                    onAllowKindAlways={agent.allowKindAlways}
                                    onOpenVideoAt={filePreview.openVideoAt}
                                    onOpenPreview={filePreview.open}
                                    onOpenInExplorer={host.openInExplorer}
                                    onOpenScore={filePreview.openScore}
                                    onCopy={copyMessage}
                                    onEdit={editMessage}
                                    onLoadDetails={thread.loadMessageDetails}
                                    onDeleteCameraWords={thread.loading ? undefined : thread.deleteCameraWords}
                                />
                                </MessageBoundary>
                            ))}
                        </ChatThreadView>

                        <ChatComposer
                            composer={composer}
                            loading={thread.loading}
                            onSend={sendFromComposer}
                            permissionMode={agent.permissionMode}
                            fullAccessAllowed={agent.fullAccessAllowed}
                            onTogglePermission={togglePermissionMode}
                            thinking={agent.thinking}
                            contextUsage={thread.contextUsage}
                            models={agent.models}
                            activeModel={agent.activeModel}
                            onSelectModel={agent.selectModel}
                            notice={composerNotice.notice}
                            voiceInput={agent.voiceInput}
                            speechOutput={agent.speechOutput}
                            cameraOffered={agent.cameraOffered}
                            onNotice={composerNotice.show}
                            voiceConversation={voiceConversation}
                            autoFocus={autoFocus}
                        />
                    </>
                )}
            </div>
            </div>
            {thumbnailInos.size > 0 && <host.PresentedThumbnailSync inos={thumbnailInos} />}
            {filePreview.isOpen && (
                <host.BackLayer onBack={filePreview.reset}>
                    {(close) => (
                        <>
                            {filePreview.target && (
                                <host.FilePreview
                                    file={filePreview.target.record}
                                    fileUuid={filePreview.target.uuid}
                                    filename={filePreview.target.filename}
                                    videoStartMs={filePreview.target.videoStartMs}
                                    onClose={close}
                                    onPrev={filePreview.hasPrev ? () => filePreview.move(-1) : undefined}
                                    onNext={filePreview.hasNext ? () => filePreview.move(1) : undefined}
                                    hasPrev={filePreview.hasPrev}
                                    hasNext={filePreview.hasNext}
                                />
                            )}
                            {filePreview.score && <ChatScoreDialog attachment={filePreview.score} onClose={close} />}
                        </>
                    )}
                </host.BackLayer>
            )}
        </div>
    );
};

export default ChatInterface;
