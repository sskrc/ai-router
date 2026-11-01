import type { ChatPictures } from './chatImagePolicy';
import type { ChatFileRecord, ChatTransport } from './chatTransport';
import { isImageFile, isVideoFile } from '@rag-system/ui-kit/utils/fileUtils';
import type { ContextUsage, Message, PresentedFileItem, RunCodeFigure, SearchImageItem, SourceItem, TodoItem, TodoStatus, ToolTraceItem } from './chatTypes';

/**
 * Merging the pieces that arrive across a streamed answer.
 *
 * Sources and presented files come in over several chunks and must be
 * de-duplicated as they land, and the timeline needs to know whether a
 * message has anything to show yet.
 */

export const mergeSources = (existing: SourceItem[] = [], incoming: SourceItem[] = []) => {
    const merged: SourceItem[] = [];
    const seen = new Set<string>();
    [...existing, ...incoming].forEach((source) => {
        const key = source.source_key || `${source.uuid}:${source.unit_index ?? 'x'}:${source.unit_type ?? 'x'}`;
        if (seen.has(key)) return;
        seen.add(key);
        merged.push(source);
    });
    return merged;
};

/**
 * Update the approval card of `operationId`, and the message that holds it.
 *
 * Found by the operation's id, not by position: an operation answers seconds
 * or minutes after the click (a download returns when it is done), and the
 * thread on screen by then may be another conversation, whose card at the
 * same position belonged to something else (PA-195). Only the top-level
 * cards carry the buttons; a sub-agent's nested card is settled through its
 * parent's. Returns `messages` itself when no card matches.
 */
export const updateOperationCard = (
    messages: Message[],
    operationId: string,
    updateTrace: (trace: ToolTraceItem) => ToolTraceItem,
    updateMessage: (message: Message) => Message = (message) => message,
): Message[] => {
    if (!operationId) return messages;
    const holds = (trace: ToolTraceItem) => trace.pending_operation?.operation_id === operationId;
    const index = messages.findIndex((message) => (message.toolTrace || []).some(holds));
    if (index < 0) return messages;
    const next = [...messages];
    const target = messages[index];
    next[index] = updateMessage({
        ...target,
        toolTrace: (target.toolTrace || []).map((trace) => (holds(trace) ? updateTrace(trace) : trace)),
    });
    return next;
};

/**
 * The files a generation call kept in the conversation (`output=chat`): the
 * call's result lists them as attachments, and the trace's card plays or
 * shows them where the call is.
 */
export const generatedFilesOf = (trace: ToolTraceItem): RunCodeFigure[] => {
    const list: unknown = trace.generated;
    if (!Array.isArray(list)) return [];
    return list.filter(
        (file): file is RunCodeFigure => typeof file === 'object' && file !== null && typeof (file as { id?: unknown }).id === 'string',
    );
};

/**
 * The search results a call's line draws, with the picture each is drawn
 * from: the thumbnail the server filed in the conversation, or a picture the
 * chat may load by itself (`isChatImageSrc`). A search's other pictures are
 * elsewhere and are never loaded (security-review-2026-10-07.md SC-52); drawn
 * as empty frames they said nothing (chat-ui-feedback-2026-10-29.md U7).
 */
export const drawnSearchImages = (trace: ToolTraceItem, pictures: ChatPictures): Array<{ image: SearchImageItem; src: string }> => (
    (trace.images ?? []).flatMap((image) => {
        if (image.thumbnail_id) return [{ image, src: pictures.attachmentUrl(image.thumbnail_id) }];
        const src = [image.thumbnail_url, image.image_url].find((url) => url && pictures.mayLoad(url));
        return src ? [{ image, src }] : [];
    })
);

/**
 * The attachment cards to draw on a message.
 *
 * `run_code` files the pictures it produced as attachments so they survive a
 * reload and are cleaned up with the conversation. The trace block already
 * draws them next to the code and the output that made them, so drawing the
 * same chart again as a card above the answer is the same image twice.
 * Anything the user attached is untouched.
 */
export const attachmentsToShow = (message: Message) => {
    const attachments = message.attachments;
    if (!attachments || attachments.length === 0) return attachments;
    // A simulation's page is filed the same way and drawn by its own card.
    const figureIds = new Set(
        (message.toolTrace || []).flatMap((trace) => [
            ...(trace.figures || []).map((figure) => figure.id),
            ...(trace.simulation ? [trace.simulation.id] : []),
            // A generation's files are drawn by the call's own card.
            ...generatedFilesOf(trace).map((file) => file.id),
            // A search's thumbnails, by its grid.
            ...(trace.images || []).flatMap((image) => (image.thumbnail_id ? [image.thumbnail_id] : [])),
        ]),
    );
    if (figureIds.size === 0) return attachments;
    const rest = attachments.filter((attachment) => !figureIds.has(attachment.id));
    return rest.length > 0 ? rest : undefined;
};

export const mergePresentedFiles = (existing: PresentedFileItem[] = [], incoming: PresentedFileItem[] = []) => {
    const merged: PresentedFileItem[] = [];
    const seen = new Set<string>();
    [...existing, ...incoming].forEach((file) => {
        const path = String(file?.path || '').trim();
        const uuid = String(file?.uuid || '').trim();
        if (!path && !uuid) return;
        const key = path || uuid;
        if (seen.has(key)) return;
        seen.add(key);
        merged.push({
            ...file,
            path,
            uuid: uuid || undefined,
            filename: file.filename || path.split('/').filter(Boolean).pop() || path || 'File',
        });
    });
    return merged;
};

/**
 * Cards the preview overlay can page through with prev/next: files with a
 * uuid, in card order. Folders and unresolved paths stay as cards but are
 * skipped when paging, the same as they can't be opened directly.
 */
export const previewablePresentedFiles = (items: PresentedFileItem[] = []): PresentedFileItem[] =>
    items.filter((file) => Boolean(file.uuid?.trim()) && !file.is_dir);

export const resolvePresentedFile = async (transport: ChatTransport, token: string): Promise<ChatFileRecord | undefined> => {
    try {
        return await transport.fileRecord(token);
    } catch {
        return undefined;
    }
};

/**
 * Files an executed download reported (`uploaded`), as cards. The click path
 * built these inline; the auto-approved path gets them from the tool event,
 * so both read the same shape here.
 */
export const presentedFilesFromUploaded = (uploaded: unknown): PresentedFileItem[] => {
    if (!Array.isArray(uploaded)) return [];
    return uploaded
        .map((item): PresentedFileItem | null => {
            if (!item || typeof item !== 'object') return null;
            const typed = item as Record<string, unknown>;
            const path = String(typed.path || '').trim();
            if (!path) return null;
            const uuid = String(typed.uuid || '').trim();
            return {
                path,
                filename: String(
                    typed.filename
                    || path.split('/').filter(Boolean).pop()
                    || path,
                ),
                uuid: uuid || undefined,
                ino: typeof typed.ino === 'number' ? typed.ino : undefined,
                content_version: typeof typed.content_version === 'number' ? typed.content_version : undefined,
                kind: typeof typed.kind === 'string' ? typed.kind : undefined,
                size: typeof typed.size === 'number' ? typed.size : undefined,
                is_dir: typeof typed.is_dir === 'boolean' ? typed.is_dir : undefined,
            };
        })
        .filter((item): item is PresentedFileItem => item !== null);
};

const TODO_STATUSES: TodoStatus[] = ['pending', 'in_progress', 'completed', 'cancelled'];

/** The `todo` event's items, dropping anything malformed. */
export const todoItemsFromPayload = (items: unknown): TodoItem[] => {
    if (!Array.isArray(items)) return [];
    return items
        .map((item, index): TodoItem | null => {
            if (!item || typeof item !== 'object') return null;
            const typed = item as Record<string, unknown>;
            const content = typeof typed.content === 'string' ? typed.content.trim() : '';
            if (!content) return null;
            const status = TODO_STATUSES.includes(typed.status as TodoStatus) ? typed.status as TodoStatus : 'pending';
            const priority = typed.priority === 'high' || typed.priority === 'medium' || typed.priority === 'low'
                ? typed.priority
                : undefined;
            return {
                id: typeof typed.id === 'string' && typed.id.trim() ? typed.id.trim() : `t${index + 1}`,
                content,
                status,
                ...(priority ? { priority } : {}),
            };
        })
        .filter((item): item is TodoItem => item !== null)
        .slice(0, 30);
};

/**
 * How the presented-file cards are laid out
 * (ai-chat-presented-files-layout-2026-09-28.md).
 *
 * `present_files` copies its one `note` onto every file of the call, and a
 * call's files sit next to each other, so a run of the same note is one call
 * and the note is drawn once per run. The folder is drawn once when every
 * file is in it. Pictures and videos that have a thumbnail go in a tile
 * grid, everything else in one-line rows.
 */
export interface PresentedFileGroup {
    note: string;
    tiles: PresentedFileItem[];
    rows: PresentedFileItem[];
}

export interface PresentedFileLayout {
    /** The folder every file is in, or null when they differ. */
    folder: string | null;
    groups: PresentedFileGroup[];
    /** Every file in the order it is drawn: what the preview steps through. */
    ordered: PresentedFileItem[];
}

/** `/a/b/c.jpg` → `/a/b`, `/c.jpg` → `/`; empty for a card without a path. */
export const presentedFileFolder = (path: string) => {
    const trimmed = path.trim().replace(/\/+$/, '');
    if (!trimmed) return '';
    const index = trimmed.lastIndexOf('/');
    return index <= 0 ? '/' : trimmed.slice(0, index);
};

const isPresentedFileTile = (file: PresentedFileItem) => {
    if (file.is_dir || !file.uuid?.trim()) return false;
    const name = file.filename || file.path;
    return isImageFile(name) || isVideoFile(name);
};

export const presentedFileLayout = (items: PresentedFileItem[]): PresentedFileLayout => {
    const groups: PresentedFileGroup[] = [];
    items.forEach((file) => {
        const note = (file.note || '').trim();
        let group = groups[groups.length - 1];
        if (!group || group.note !== note) {
            group = { note, tiles: [], rows: [] };
            groups.push(group);
        }
        (isPresentedFileTile(file) ? group.tiles : group.rows).push(file);
    });
    const folders = new Set(items.map((file) => presentedFileFolder(file.path)).filter(Boolean));
    return {
        folder: folders.size === 1 ? [...folders][0] : null,
        groups,
        ordered: groups.flatMap((group) => [...group.tiles, ...group.rows]),
    };
};

/**
 * The answer as it streams (ai-chat-answer-streaming-2026-09-28.md).
 *
 * A step's `draft_token` text goes into the answer at once, and `draft`
 * remembers where that step's text starts. When the step turns out not to be
 * the answer — it called a tool, or the loop sent the reply back to the
 * model — the step's `assistant_text` takes the text back out again.
 */
export interface StreamedAnswer {
    content: string;
    draft: { step: number | undefined; start: number } | null;
}

export const appendDraftToken = (answer: StreamedAnswer, chunk: string, step: number | undefined): StreamedAnswer => ({
    content: `${answer.content}${chunk}`,
    draft: answer.draft && answer.draft.step === step ? answer.draft : { step, start: answer.content.length },
});

/** The same object back when `step` has no draft to take. */
export const takeBackDraft = (answer: StreamedAnswer, step: number | undefined): StreamedAnswer => {
    if (!answer.draft || answer.draft.step !== step) return answer;
    return { content: answer.content.slice(0, answer.draft.start), draft: null };
};

export const messageHasTimelineActivity = (message: Message) => (
    Boolean(message.content.trim())
    || Boolean((message.thinking || '').trim())
    || (message.thinkingChars ?? 0) > 0
    || Boolean(message.toolTrace && message.toolTrace.length > 0)
);

/**
 * The `context` event, or the `context_usage` field of the final `metadata`.
 * A reading without a prompt count says nothing about how full the window
 * is, so it is dropped rather than drawn as zero.
 */
export const contextUsageFromPayload = (payload: unknown): ContextUsage | null => {
    if (!payload || typeof payload !== 'object') return null;
    const typed = payload as Record<string, unknown>;
    const promptTokens = typed.prompt_tokens;
    if (typeof promptTokens !== 'number' || !Number.isFinite(promptTokens) || promptTokens < 0) return null;
    const contextLength = typed.context_length;
    return {
        promptTokens,
        completionTokens: typeof typed.completion_tokens === 'number' && typed.completion_tokens >= 0
            ? typed.completion_tokens
            : 0,
        contextLength: typeof contextLength === 'number' && contextLength > 0 ? contextLength : null,
        ...(typed.estimated === true ? { estimated: true } : {}),
    };
};

/**
 * How full the window is, 0-100, or null when the backend published no
 * window size. Rounded down so a gauge never reads 100% while there is
 * still room, and clamped because a server may count the prompt slightly
 * differently from the window it enforces.
 */
export const contextUsagePercent = (usage: ContextUsage | null): number | null => {
    if (!usage || usage.contextLength === null) return null;
    return Math.max(0, Math.min(100, Math.floor((usage.promptTokens / usage.contextLength) * 100)));
};

/** The tone the gauge draws in. Amber from 75%, red from 90%. */
export const contextUsageLevel = (percent: number): 'ok' | 'warn' | 'danger' => {
    if (percent >= 90) return 'danger';
    if (percent >= 75) return 'warn';
    return 'ok';
};

/** The player's owner (`speechPlayer`) of the spoken conversation's reading of an answer. */
export const chatReadingOwner = (message: Message, index: number): string => `chat:${message.rowKey ?? index}`;
