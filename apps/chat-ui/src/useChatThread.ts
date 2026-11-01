import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { ScreenEvent } from '@rag-system/ai-types/turn';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import useFrameBatchedState from './useFrameBatchedState';
import { randomUUID } from '@rag-system/ui-kit/utils/randomId';
import type { ChatAttachment, ChatAttachmentPayload, ContextUsage, Message, ToolTraceItem } from './chatTypes';
import { attachmentPayloads, sentAttachments } from './chatAttachments';
import {
    appendDraftToken,
    contextUsageFromPayload,
    mergePresentedFiles,
    takeBackDraft,
    todoItemsFromPayload,
    updateOperationCard,
} from './chatMessages';
import type { StreamedAnswer } from './chatMessages';
import {
    appendChildTrace,
    appendThinkingChunk,
    applyMetadata,
    markStopped,
    numberTurnRows,
    cameraWordsFromEvent,
    traceItemFromResult,
    traceItemFromStart,
    upsertSubagent,
    withEventFilesAndSources,
    withoutDraftOf,
    withoutDrafts,
    withToolDraft,
    withStatus,
    withToolProgress,
} from './chatStreamEvents';
import { readChatEvents } from './chatStream';
import { isChatAbort, useChatTransport } from './chatTransport';
import type { ChatTurnRequest } from './chatTransport';
import {
    fetchUserMessageSeq,
    hasRunningTurn,
    hydrateStoredMessages,
    isChatBusy,
    isTurnInProgress,
    restoreAbridgedTrace,
    stopChatTurn,
    waitForTurnToEnd,
} from './chatSessionsApi';
import type { ChatSessionDetail } from './chatSessionsApi';
import { createTurnController } from './turnController';
import type { ChatTurn, ViewStamp } from './turnController';
import type { OperationFollowUp } from './operationFollowUp';
import { openQuestionId } from './askUser';
import { jobIdsIn } from './useJobRows';
import type { useChatJobs } from './useChatJobs';
import type { useChatSessions } from './useChatSessions';
import type { useChatAgentSettings } from './useChatAgentSettings';

/**
 * How long a message waits for the server to finish with a turn this screen
 * stopped (or an edit's truncate) before it is handed back as "still
 * answering" (PA-194). A stopped turn usually ends within a second; one
 * still waiting for the GPU does not stop until it has it.
 */
const SEND_SETTLE_WAIT_MS = 15_000;
/** How long the screen follows a stopped turn to see it end. */
const STOPPED_TURN_WAIT_MS = 120_000;

/** Where an approval was clicked: the view, and the model that conversation answers with. */
export type OperationOrigin = ViewStamp & { modelId: string | null };

export interface ChatSendRequest {
    text?: string;
    attachments?: ChatAttachment[];
    requestText?: string;
    suppressUserBubble?: boolean;
    /**
     * The approval card this turn answers, and how it went. The server
     * tells the model from what it ran (security-review-fixes-2026-10-07.md SC-56).
     */
    operationFollowUp?: OperationFollowUp;
    /**
     * The view a follow-up belongs to. It is sent only while that view is
     * still on screen; the conversation is never taken from a closure (PA-195).
     */
    origin?: ViewStamp;
    /** The bubbles are up: the composer lets go of what it sent. */
    onStart?: () => void;
    /** The conversation was still answering an earlier message: the caller takes the message back. */
    onRefused?: () => void;
}

interface ChatThreadDeps {
    sessions: ReturnType<typeof useChatSessions>;
    agent: ReturnType<typeof useChatAgentSettings>;
    jobs: ReturnType<typeof useChatJobs>;
    jobRows: { lookUp: (jobIds: string[]) => void };
    /** The file the chat is about (the preview's Ctrl+L panel). */
    selectedFileUuid?: string;
    /** A line under the composer: why something did not happen. */
    notify: (text: string) => void;
}

const records = (value: unknown): Record<string, unknown>[] => (
    Array.isArray(value) ? value.filter((item): item is Record<string, unknown> => Boolean(item) && typeof item === 'object') : []
);

/**
 * The conversation on screen and the turns this mount reads: loading a
 * conversation (and joining a turn still running in it), drawing each stream
 * event, sending, stopping, cutting the thread for an edit, and the hidden
 * turn that tells the model how an approval went.
 *
 * Each mount (the tab and the preview panel) has its own turn controller;
 * anything that awaits checks its stamp before it draws (PA-195).
 */
export const useChatThread = ({ sessions, agent, jobs, jobRows, selectedFileUuid, notify }: ChatThreadDeps) => {
    const { t, i18n } = useTranslation();
    const transport = useChatTransport();
    const [messages, setMessages] = useFrameBatchedState<Message[]>([]);
    // Older messages the server still has above the first one shown (pages of 50).
    const [hasOlder, setHasOlder] = useState(false);
    const loadingOlderRef = useRef(false);
    const [loading, setLoading] = useState(false);
    // How full the model's window was on the latest agent step, for the
    // composer's gauge (chat-context-gauge-2026-09-22.md). It outlives the
    // turn on purpose: the last reading is what the next turn starts from.
    const [contextUsage, setContextUsage] = useState<ContextUsage | null>(null);
    const messagesRef = useRef<Message[]>([]);
    const [turns] = useState(createTurnController);

    useEffect(() => {
        messagesRef.current = messages;
    }, [messages]);

    // Only the reading stops: the turn answers on the server, and opening
    // the chat again joins it (chat-turn-stop-2026-09-30.md).
    useEffect(() => () => { turns.leave(); }, [turns]);

    const updateLastAssistantMessage = (updater: (message: Message) => Message) => {
        setMessages((prev) => {
            if (prev.length === 0) return prev;
            const lastIndex = prev.length - 1;
            if (prev[lastIndex].role !== 'assistant') return prev;
            const updated = [...prev];
            updated[lastIndex] = updater(updated[lastIndex]);
            return updated;
        });
    };

    /** Draw a conversation from the server's rows. */
    const restoreConversation = (detail: ChatSessionDetail) => {
        const restored = hydrateStoredMessages(detail.messages, t('chat.stopped'), transport.attachmentUrl)
            .map((message) => ({
                ...message,
                presentedFiles: message.presentedFiles ? mergePresentedFiles([], message.presentedFiles) : undefined,
            }));
        jobRows.lookUp(jobIdsIn(restored));
        setMessages(restored);
        setHasOlder(detail.has_more);
        // The gauge starts from where this conversation left off rather than
        // from nothing (chat-context-gauge-2026-09-22.md).
        setContextUsage(
            detail.last_prompt_tokens === null
                ? null
                : { promptTokens: detail.last_prompt_tokens, completionTokens: 0, contextLength: detail.last_context_length },
        );
        // The conversation carries its own model; the browser's last choice
        // only seeds a new one.
        agent.adoptConversationModel(detail.model_id);
    };

    const applyStreamPayload = (event: ScreenEvent, answerRef: { current: StreamedAnswer }) => {
        switch (event.type) {
            case 'todo': {
                const items = todoItemsFromPayload(event.items);
                updateLastAssistantMessage((message) => ({ ...message, todos: items }));
                return;
            }
            case 'subagent_start':
            case 'subagent_done':
                updateLastAssistantMessage((message) => upsertSubagent(message, event));
                return;
            case 'session': {
                // The server has written this turn's rows. The numbers are
                // what editing a message needs, and the title is what it just
                // named the conversation (ai-chat-session-storage-2026-09-23.md).
                setMessages((prev) => numberTurnRows(prev, event.user_seq, event.assistant_seq, cameraWordsFromEvent(event.camera), event.row_id));
                if (event.title !== undefined) sessions.noteTitle(event.session_id, event.title);
                return;
            }
            case 'context': {
                // Each step reports the whole prompt it read, so this
                // replaces the reading instead of adding to it.
                const usage = contextUsageFromPayload(event);
                if (usage) setContextUsage(usage);
                return;
            }
            case 'status':
                updateLastAssistantMessage((message) => withStatus(message, event));
                return;
            case 'tool_draft':
                updateLastAssistantMessage((message) => withToolDraft(message, event));
                return;
            case 'tool_progress': {
                // A long tool (a transcription) saying what it is waiting on;
                // the running card shows the latest line.
                const { call_id: callId, message: line } = event;
                if (callId) updateLastAssistantMessage((message) => withToolProgress(message, callId, line));
                return;
            }
            case 'metadata': {
                const finalUsage = contextUsageFromPayload(event.context_usage);
                if (finalUsage) setContextUsage(finalUsage);
                updateLastAssistantMessage((message) => applyMetadata(withoutDrafts(message), event));
                return;
            }
            case 'assistant_text': {
                // The step's streamed text was not the answer: it leaves the
                // answer and, unless blank, joins the trace.
                const { step, content } = event;
                const before = answerRef.current;
                answerRef.current = takeBackDraft(before, step);
                const answer = answerRef.current.content;
                const tookBack = answerRef.current !== before;
                if (!content.trim()) {
                    if (tookBack) updateLastAssistantMessage((message) => ({ ...message, content: answer }));
                    return;
                }
                const trace: ToolTraceItem = {
                    type: 'assistant_text',
                    tool: 'assistant',
                    step,
                    label: t('chat.assistantLabel'),
                    content,
                    discarded: event.discarded || undefined,
                };
                updateLastAssistantMessage((message) => ({
                    ...message,
                    content: tookBack ? answer : message.content,
                    toolTrace: [...(message.toolTrace || []), trace],
                }));
                return;
            }
            case 'tool_start': {
                const trace = traceItemFromStart(event);
                const agentId = trace.agent_id;
                updateLastAssistantMessage((message) => (agentId
                    ? appendChildTrace(message, agentId, event.agent_label || '', trace)
                    : { ...message, toolTrace: [...(withoutDraftOf(message, trace.tool, trace.step).toolTrace || []), trace] }));
                return;
            }
            case 'tool_result':
            case 'tool_error': {
                const trace = traceItemFromResult(event);
                const agentId = trace.agent_id;
                updateLastAssistantMessage((message) => (agentId
                    ? appendChildTrace(message, agentId, event.agent_label || '', trace)
                    : { ...message, toolTrace: [...(message.toolTrace || []), trace] }));
                if (event.type === 'tool_result') jobs.registerJobs(records(event.jobs));
                updateLastAssistantMessage((message) => withEventFilesAndSources(message, event));
                return;
            }
            case 'thinking': {
                const chunk = event.content;
                if (!chunk) return;
                const label = t('chat.thinking.label');
                updateLastAssistantMessage((message) => appendThinkingChunk(message, chunk, event.step, label));
                return;
            }
            case 'draft_token':
            case 'token': {
                const chunk = event.content;
                answerRef.current = event.type === 'draft_token'
                    ? appendDraftToken(answerRef.current, chunk, event.step)
                    : { ...answerRef.current, content: `${answerRef.current.content}${chunk}` };
                const answer = answerRef.current.content;
                updateLastAssistantMessage((message) => ({ ...message, content: answer }));
                return;
            }
            default:
        }
    };

    /**
     * Join a turn that is still running in this conversation — sent from
     * another tab, or from this one before it switched away — instead of
     * showing an empty bubble until a reload finds the answer. The server
     * replays the turn's events from the start and follows the rest, so the
     * bubble is drawn by the same code the sending tab uses
     * (ai-chat-multi-session-remaining-2026-09-28.md).
     */
    const followRunningTurn = async (stamp: ViewStamp) => {
        const sessionId = stamp.sessionId;
        if (!sessionId || !turns.isShowing(stamp) || turns.current()) return;
        const turn = turns.begin(sessionId, { joined: true });
        const reload = async () => {
            try {
                const detail = await transport.fetchSession(sessionId);
                if (turns.isShowing(stamp)) restoreConversation(detail);
            } catch {
                // The next open of the conversation reads it again.
            }
        };
        let body: Awaited<ReturnType<typeof transport.followTurn>>;
        try {
            body = await transport.followTurn(sessionId, turn.controller.signal);
        } catch {
            turns.finish(turn);
            return;
        }
        if (!turns.isLive(turn)) return;
        if (body === 'idle') {
            // It ended between the two requests: the stored rows are the answer.
            turns.finish(turn);
            await reload();
            return;
        }
        setLoading(true);
        updateLastAssistantMessage((message) => ({
            ...message,
            content: '',
            thinking: undefined,
            toolTrace: [],
            sources: [],
            presentedFiles: [],
            isStreaming: true,
        }));
        let finished = false;
        try {
            finished = await readChatEvents(body, (event) => {
                if (turns.isLive(turn)) applyStreamPayload(event, turn.answer);
            });
        } catch {
            // Left: the reader switched away, pressed stop or closed the chat.
        }
        if (turns.finish(turn)) {
            setLoading(false);
            updateLastAssistantMessage((message) => ({ ...message, isStreaming: false }));
        }
        // Cut off before the end (too far behind, or the connection dropped):
        // what is stored is more complete than what was drawn.
        if (!finished && !turn.controller.signal.aborted && turns.isShowing(stamp)) await reload();
    };

    // Load whichever conversation is open. The thread is a view of the
    // server's rows now, so switching sessions is a fetch, not a merge
    // (ai-chat-session-storage-2026-09-23.md).
    const showConversation = useEventCallback((sessionId: string | null) => {
        // Already on screen: the conversation `send` created for the message
        // it is sending.
        if (turns.view().sessionId === sessionId) return;
        // Leaving a conversation stops reading the turn in it; the turn
        // itself runs on, and coming back joins it again.
        const stamp = turns.show(sessionId);
        if (!sessionId) {
            setMessages([]);
            setHasOlder(false);
            setContextUsage(null);
            return;
        }
        void (async () => {
            try {
                const detail = await transport.fetchSession(sessionId);
                if (!turns.isShowing(stamp)) return;
                restoreConversation(detail);
                if (hasRunningTurn(detail)) void followRunningTurn(stamp);
            } catch (error) {
                if (!turns.isShowing(stamp)) return;
                console.warn('Failed to load the conversation:', error);
                setMessages([]);
                notify(t('chat.sessions.loadFailed'));
            }
        })();
    });
    const activeSessionId = sessions.activeId;
    useEffect(() => {
        showConversation(activeSessionId);
    }, [activeSessionId, showConversation]);

    /** What a turn is asked with. */
    const turnRequest = (fields: {
        text: string;
        attachments: ChatAttachmentPayload[];
        sessionId: string;
        operationFollowUp?: OperationFollowUp;
        hidden: boolean;
        selectedFileUuid?: string;
        modelId?: string | null;
    }): ChatTurnRequest => {
        const settings = agent.current();
        return {
            text: fields.text,
            attachments: fields.attachments,
            session_id: fields.sessionId,
            operation_followup: fields.operationFollowUp ?? null,
            hidden_user_message: fields.hidden,
            selected_file_uuid: fields.selectedFileUuid,
            language: i18n.language,
            model_id: fields.modelId !== undefined ? fields.modelId : settings.modelId,
            permission_mode: settings.permissionMode,
            auto_approve_kinds: settings.autoApproveKinds,
            // The approval's follow-up goes through here too, so it carries the same value.
            thinking: settings.thinking,
            thinking_level: settings.thinkingLevel,
        };
    };

    /**
     * Stop the turn on the server. Aborting only the reading left it running
     * there, holding the conversation (the next message got 409) and writing
     * the rest of the answer (PA-194). The request goes out before the
     * caller lets go of the reading. The next message waits for the turn to
     * wind down; the returned promise says when it has.
     */
    const stopServerTurn = (sessionId: string): Promise<void> => {
        const ended = stopChatTurn(transport, sessionId).then((stopped) => (
            stopped ? waitForTurnToEnd(transport, sessionId, AbortSignal.timeout(STOPPED_TURN_WAIT_MS)) : undefined
        ));
        turns.settle(sessionId, ended);
        return ended;
    };

    /** Stop the answer. A joined turn too: stop means the answer stops, whichever tab asked. The server keeps what streamed, marked stopped. */
    const stop = useEventCallback(() => {
        const running = turns.current();
        if (!running) return;
        void stopServerTurn(running.sessionId);
        turns.leave();
        setLoading(false);
        const stoppedText = t('chat.stopped');
        updateLastAssistantMessage((message) => markStopped(message, stoppedText));
    });

    /**
     * Send a message (or an approval's hidden follow-up). Returns 'refused'
     * when the conversation was still answering an earlier message and wrote
     * nothing of this one.
     */
    const send = useEventCallback(async (request: ChatSendRequest): Promise<'refused' | undefined> => {
        // The controller, not `loading`: a follow-up runs after waiting.
        if (turns.current()) return undefined;
        const text = request.text ?? '';
        const attachments = request.attachments ?? [];
        const { operationFollowUp, onRefused } = request;
        if (!text.trim() && attachments.length === 0 && !operationFollowUp) return undefined;
        // Every turn belongs to a conversation; without one the server would
        // answer with no memory of the last message.
        let view = request.origin ?? turns.view();
        if (!turns.isShowing(view)) return undefined;
        if (!view.sessionId) {
            const created = await sessions.startNew(agent.current().modelId);
            if (!created || !turns.isShowing(view)) {
                if (!created) notify(t('chat.sessions.loadFailed'));
                return undefined;
            }
            // The screen moves to the conversation just made, said out loud
            // here: the load then finds it shown and keeps the bubbles.
            view = turns.show(created);
        }
        const sessionId = view.sessionId as string;

        // The user's words alone: the server tells the model of the files
        // (chat-media-output-and-noise-2026-10-28.md), and records the words.
        const requestText = request.requestText ?? text;
        const suppressUserBubble = request.suppressUserBubble ?? false;
        // A message sent while the model's question waits goes past it: the
        // card settles as answered from the composer, and the server tells
        // the model to read the message (chat-ask-user-2026-10-29.md).
        const passedQuestion = suppressUserBubble || operationFollowUp ? null : openQuestionId(messagesRef.current);
        const followUp: OperationFollowUp | undefined = passedQuestion
            ? { operation_id: passedQuestion, outcome: 'skipped' }
            : operationFollowUp;
        const settleQuestion = (status: 'pending' | 'skipped') => {
            if (passedQuestion) setMessages((prev) => updateOperationCard(prev, passedQuestion, (trace) => ({ ...trace, operation_status: status })));
        };
        const userMsg: Message = {
            role: 'user',
            rowKey: randomUUID(),
            content: text,
            attachments: sentAttachments(attachments, transport.attachmentUrl),
        };
        const initialAssistantMsg: Message = { role: 'assistant', rowKey: randomUUID(), content: '', sources: [], presentedFiles: [], toolTrace: [], isStreaming: true };
        // A hidden follow-up continues the last answer's bubble.
        const lastAnswer = suppressUserBubble
            ? [...messagesRef.current].reverse().find((message) => message.role === 'assistant')?.content || ''
            : '';
        const streamingContent = lastAnswer ? `${lastAnswer}${lastAnswer.endsWith('\n') ? '' : '\n'}` : '';

        request.onStart?.();
        settleQuestion('skipped');
        if (suppressUserBubble) updateLastAssistantMessage((message) => ({ ...message, isStreaming: true }));
        else setMessages((prev) => [...prev, userMsg, initialAssistantMsg]);
        const turn: ChatTurn = turns.begin(sessionId, { content: streamingContent });
        setLoading(true);

        // The conversation is still answering an earlier message, and the
        // server wrote nothing of this one: the bubbles go, and the message
        // goes back to whoever sent it with the reason. It used to read
        // "failed to connect" and the message was gone (PA-194).
        const giveBack = (): 'refused' => {
            if (suppressUserBubble) updateLastAssistantMessage((message) => ({ ...message, isStreaming: false }));
            else setMessages((prev) => prev.filter((message) => message !== userMsg && message !== initialAssistantMsg));
            settleQuestion('pending');
            onRefused?.();
            return 'refused';
        };

        try {
            // A turn this screen stopped, or an edit's truncate, may still be
            // settling on the server; this message goes after it.
            if (!(await turns.settled(sessionId, SEND_SETTLE_WAIT_MS))) {
                return turns.isLive(turn) ? giveBack() : undefined;
            }
            if (!turns.isLive(turn)) return undefined;
            const body = await transport.startTurn(turnRequest({
                text: requestText,
                attachments: attachmentPayloads(attachments),
                sessionId,
                operationFollowUp: followUp,
                hidden: suppressUserBubble,
                selectedFileUuid: selectedFileUuid?.trim() || undefined,
            }), turn.controller.signal);
            await readChatEvents(body, (event) => {
                if (turns.isLive(turn)) applyStreamPayload(event, turn.answer);
            });
            if (turns.isLive(turn)) updateLastAssistantMessage((message) => ({ ...message, isStreaming: false }));
        } catch (err) {
            // Stopped, edited away or left for another conversation: whoever
            // ended the turn has drawn the bubble already.
            if (!turns.isLive(turn)) return undefined;
            if (isTurnInProgress(err)) return giveBack();
            // Refused before anything was written, as the busy chat could not take it:
            // the bubble says so, in words, where the answer would be.
            if (isChatBusy(err)) {
                const busyText = t('chat.errors.chatBusy');
                updateLastAssistantMessage((message) => ({ ...message, content: busyText, isStreaming: false }));
                return undefined;
            }
            // The transport reports an abort as a canceled ChatTransportError, not as
            // an AbortError: a stop or an edit while the request was still
            // going out read as a failed connection, and the edit wrote that
            // over the previous answer (PA-284).
            if (isChatAbort(err)) {
                const stoppedText = t('chat.stopped');
                updateLastAssistantMessage((message) => markStopped(message, stoppedText));
                return undefined;
            }
            console.error('Chat error:', err);
            updateLastAssistantMessage((message) => ({ ...message, content: t('chat.errors.failedToConnect'), isStreaming: false }));
        } finally {
            // Only the turn still being read lets go of the composer: a turn
            // started since (here or after a switch) keeps it.
            if (turns.finish(turn)) setLoading(false);
        }
        return undefined;
    });

    /**
     * Cut the thread at the message being edited, here and on the server, or
     * the next turn would be answered against a history the user has already
     * walked back. A turn still running is stopped first: it would refuse
     * the edited message (409) and write its rows after the truncate
     * (PA-194). `restoring` is the composer reading back the message's
     * attachments, which the truncate deletes on the server (PA-246).
     */
    const truncateFrom = useEventCallback((messageIndex: number, message: Message, restoring: Promise<unknown>) => {
        const view = turns.view();
        const running = turns.current();
        const runningEnded = running ? stopServerTurn(running.sessionId) : null;
        if (running) {
            turns.leave();
            setLoading(false);
        }
        setMessages((prev) => prev.slice(0, messageIndex));
        const sessionId = view.sessionId;
        if (!sessionId) return;
        // Counted from the end: the newest page has it, older pages may be above.
        const fromEnd = messagesRef.current.length - messageIndex;
        turns.settle(sessionId, (async () => {
            await restoring;
            let seq = message.seq;
            if (seq === undefined) {
                // Edited before the turn's `session` event numbered the rows:
                // the stopped turn still writes them as it winds down, so wait
                // for that and find the message there.
                if (runningEnded) await runningEnded;
                seq = await fetchUserMessageSeq(transport, sessionId, fromEnd).catch(() => undefined);
            }
            if (seq === undefined) return;
            await transport.truncateSession(sessionId, seq).catch((error) => {
                console.warn('Failed to truncate the conversation:', error);
            });
        })());
    });

    /** Where an approval is clicked now. */
    const operationOrigin = useEventCallback((): OperationOrigin => ({ ...turns.view(), modelId: agent.current().modelId }));

    /**
     * Settle the approval card of `operationId` (and the message holding it),
     * but only while the screen still shows the conversation it was clicked
     * in (PA-195).
     */
    const updateOperationCardIn = useEventCallback((
        origin: ViewStamp,
        operationId: string,
        updateTrace: (trace: ToolTraceItem) => ToolTraceItem,
        updateMessage?: (message: Message) => Message,
    ) => {
        if (!turns.isShowing(origin)) return;
        setMessages((prev) => updateOperationCard(prev, operationId, updateTrace, updateMessage));
    });

    /**
     * Tell the model how an approval went, in the conversation the card was
     * in. A turn of this mount still answering there holds the
     * conversation, so the follow-up waits for it instead of colliding with
     * it (409). When the screen has moved on by then, the follow-up is sent
     * without being drawn: the server keeps it, and the conversation shows
     * it when opened again (PA-195).
     */
    const sendFollowUp = useEventCallback(async (origin: OperationOrigin, operationFollowUp: OperationFollowUp) => {
        const sessionId = origin.sessionId;
        if (!sessionId) return;
        const resumeText = t('chat.prompts.resumeRequest');
        for (let attempt = 0; attempt < 2; attempt += 1) {
            // Another tab's turn held the conversation (409): wait for it
            // once, then try again (PA-194).
            if (attempt > 0) await waitForTurnToEnd(transport, sessionId, AbortSignal.timeout(STOPPED_TURN_WAIT_MS));
            for (let running = turns.current(); running?.sessionId === sessionId; running = turns.current()) {
                await running.ended;
            }
            if (turns.isShowing(origin)) {
                const outcome = await send({ requestText: resumeText, suppressUserBubble: true, operationFollowUp, origin });
                if (outcome !== 'refused') return;
                continue;
            }
            try {
                const body = await transport.startTurn(turnRequest({
                    text: resumeText,
                    attachments: [],
                    sessionId,
                    operationFollowUp,
                    hidden: true,
                    modelId: origin.modelId,
                }));
                // Read to the end: a turn whose reader leaves is stored as stopped.
                await readChatEvents(body, () => undefined);
                return;
            } catch (error) {
                if (isTurnInProgress(error)) continue;
                console.warn('Failed to send the outcome of an operation:', error);
                return;
            }
        }
    });

    /** Leaving the conversation: nothing still in flight for it may draw into the next one (PA-195). */
    const leave = useEventCallback(() => {
        turns.show(null);
        jobs.reset();
        setMessages([]);
        setHasOlder(false);
        setLoading(false);
        setContextUsage(null);
    });

    /**
     * The page of messages above the first one shown, put in front of it
     * (the reader scrolled up to it). Only while the same conversation is on
     * screen; one page at a time.
     */
    const loadOlder = useEventCallback(async () => {
        const stamp = turns.view();
        const first = messagesRef.current[0]?.storedId;
        if (!hasOlder || !stamp.sessionId || !first || loadingOlderRef.current) return;
        loadingOlderRef.current = true;
        try {
            const detail = await transport.fetchSession(stamp.sessionId, first);
            if (!turns.isShowing(stamp)) return;
            const older = hydrateStoredMessages(detail.messages, t('chat.stopped'), transport.attachmentUrl)
                .map((message) => ({
                    ...message,
                    presentedFiles: message.presentedFiles ? mergePresentedFiles([], message.presentedFiles) : undefined,
                }));
            jobRows.lookUp(jobIdsIn(older));
            setMessages((prev) => (prev[0]?.storedId === first ? [...older, ...prev] : prev));
            setHasOlder(detail.has_more);
        } catch (error) {
            console.warn('Failed to load older messages:', error);
        } finally {
            loadingOlderRef.current = false;
        }
    });

    /**
     * What a stored message's folded part holds, fetched when it is opened:
     * the thinking the server kept, or the trace items it cut
     * (chat-history-light-2026-10-23.md).
     */
    const loadMessageDetails = useEventCallback(async (rowKey: string, part: 'thinking' | 'trace') => {
        const stamp = turns.view();
        const message = messagesRef.current.find((candidate) => candidate.rowKey === rowKey);
        if (!stamp.sessionId || !message?.storedId) return;
        const details = await transport.fetchMessageDetails(stamp.sessionId, message.storedId, part);
        if (!turns.isShowing(stamp)) return;
        setMessages((prev) => prev.map((candidate) => {
            if (candidate.rowKey !== rowKey) return candidate;
            if (part === 'thinking') return { ...candidate, thinking: details.thinking ?? '' };
            const whole = (details.tool_trace ?? []) as unknown as ToolTraceItem[];
            return { ...candidate, toolTrace: restoreAbridgedTrace(candidate.toolTrace ?? [], whole) };
        }));
    });

    /**
     * Delete the words a camera frame left in a message: the server drops
     * them from the stored conversation and from what later turns send.
     * Only between turns (the server answers 409 otherwise, and the words
     * stay), so the screen does not offer it while one is being read.
     */
    const deleteCameraWords = useEventCallback(async (rowKey: string, attachmentId: string) => {
        await transport.deleteCameraWords(attachmentId);
        setMessages((prev) => prev.map((candidate) => (candidate.rowKey !== rowKey ? candidate : {
            ...candidate,
            attachments: candidate.attachments?.map((attachment) =>
                attachment.id === attachmentId ? { ...attachment, content: undefined } : attachment),
        })));
    });

    return {
        messages,
        hasOlder,
        loadOlder,
        loadMessageDetails,
        deleteCameraWords,
        loading,
        contextUsage,
        /** A turn of this mount is being read (sent here, or joined). */
        isAnswering: () => turns.current() !== null,
        view: () => turns.view(),
        isShowing: (stamp: ViewStamp) => turns.isShowing(stamp),
        send,
        stop,
        truncateFrom,
        leave,
        operationOrigin,
        updateOperationCardIn,
        sendFollowUp,
    };
};
