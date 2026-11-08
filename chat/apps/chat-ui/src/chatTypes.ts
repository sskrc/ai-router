import type { ChatModelRow, ThinkingLevel } from '@sskrc/chat-types/chatApi';

/**
 * The shapes the chat passes around: a message and everything hanging off it
 * (attachments, sources, presented files, tool traces).
 *
 * Extracted from `AIChat.tsx` (3,519 lines) so the attachment, persistence
 * and merge helpers could move out too without importing back from the
 * component.
 */

export interface ChatAttachment {
    id: string;
    /**
     * `audio` / `video` exist only in the composer. The server files a
     * recording as `document` (its kind column predates them) and the MIME
     * type says what it is: `mediaKindOfAttachment` reads both.
     */
    kind: 'image' | 'text' | 'document' | 'audio' | 'video';
    name: string;
    mime: string;
    size: number;
    content?: string;
    dataUrl?: string;
    previewUrl?: string;
    /**
     * A file of the app's (the output of a job the app follows, `ChatHost.jobs`):
     * the app's id of it, which its transport serves (`fileUrl`). It comes by
     * its id alone, with no size. An attachment without one is a file of the
     * conversation.
     */
    appFileId?: string;
    truncated?: boolean;
    /**
     * `content` is only the start the server stored as the preview (512
     * characters): a text attachment of a conversation read back from the
     * server. Editing the message fetches the rest (PA-246).
     */
    partialContent?: boolean;
    /**
     * A recording goes up (`ChatTransport.uploadMedia`) before the message does
     * (chat-media-input-2026-09-25.md 3-A); this is the id it came back
     * with, and the id the conversation files it under.
     */
    uploadId?: string;
    /**
     * A frame of the camera shared in a spoken conversation: sent with the
     * request, shown in the bubble as a marker, and kept nowhere
     * (chat-media-input-2026-10-24.md, H2).
     */
    live?: boolean;
    /** 0..1 while the bytes are on their way. */
    uploadProgress?: number;
    uploadState?: 'uploading' | 'uploaded';
    /** The transcription the upload started on the server. */
    transcriptState?: 'none' | 'running' | 'ready' | 'failed';
    transcriptDetail?: string;
    /** Seconds, from the server's probe of the upload. */
    duration?: number;
}

export type ChatAttachmentPayload =
    | {
        kind: 'image' | 'document';
        name: string;
        mime: string;
        size: number;
        data: string;
        /** A shared camera frame: looked at this turn, kept nowhere. */
        live?: true;
    }
    | {
        kind: 'text';
        name: string;
        mime: string;
        size: number;
        content: string;
        truncated: boolean;
    }
    | {
        kind: 'audio' | 'video';
        name: string;
        mime: string;
        size: number;
        upload_id: string;
    };

/**
 * What kind of thing a file is, as the chat draws it: `'folder'` (one that
 * holds others), or one of the kinds the chat server sorts its files into
 * (`FileObject.kind`). A file of no kind the chat knows has none.
 */
export type FileKind = 'folder' | 'image' | 'audio' | 'video' | 'text' | 'document';

export const FILE_KINDS: readonly FileKind[] = ['folder', 'image', 'audio', 'video', 'text', 'document'];

/**
 * A file as the chat names one: an id, the name it is shown by, and what kind
 * it is (chat-product-split-2026-11-07.md, G9). Whose id it is says where the
 * file is: a file of the conversation (what a tool made, `generated`, and what
 * an app's tool handed over) has the chat server's id and is read at the
 * transport's `attachmentUrl(id)`; a file of the app's (`AppFile`) has the
 * app's own id, and the chat hands it back to the app's pieces.
 */
export interface FileRef {
    id: string;
    name: string;
    kind?: FileKind;
    mime?: string;
    /** Bytes. */
    size?: number;
}

/**
 * A file of the app's that an answer pointed at: a row of `presented_files`
 * (or of a download's `uploaded`), as the app's own tool wrote it. The chat
 * draws it by its name, kind, size, place and note, and hands the whole row
 * back to the app's pieces (`ChatHost.FilePreview`, `FileThumbnail`,
 * `showInApp`): what else the app put in the row is the app's, and the chat
 * reads none of it.
 */
export interface AppFile extends FileRef {
    /** Where the app keeps it, in the app's words (a notebook, a channel): drawn under the name, or once over files that share it. */
    place?: string;
    /** What the answer said of it (the note the app's tool gave the call): drawn once over a run of files that share it. */
    note?: string;
    readonly [field: string]: unknown;
}

export interface Message {
    role: 'user' | 'assistant';
    content: string;
    /**
     * A stored message's thinking, once its card was opened (the server
     * keeps the first 32,000 characters). A turn streaming here keeps its
     * thinking on the trace's `thinking` items instead.
     */
    thinking?: string;
    /** A stored message's thinking: how long it was, and its last line. */
    thinkingChars?: number;
    thinkingTail?: string;
    /** The server's id of a stored message: what its details are fetched by. */
    storedId?: string;
    attachments?: ChatAttachment[];
    /** The files of the app's the answer pointed at. */
    presentedFiles?: AppFile[];
    sources?: SourceItem[];
    toolTrace?: ToolTraceItem[];
    /** The model's checklist for this turn (`todo_write`). */
    todos?: TodoItem[];
    isStreaming?: boolean;
    statusStage?: string;
    /** What a `transcribing` stage is waiting on ("文字起こし中 (経過 30 秒)"). */
    statusDetail?: string;
    /** Bytes of the blob Ollama is pulling while `statusStage` is `model_downloading`. */
    statusProgress?: { completed: number; total: number };
    /** How many answers are ahead while `statusStage` is `slot_wait` (the model's slots go to the users in turn). */
    statusAhead?: number;
    /**
     * Where this message sits in its conversation, once the server has
     * written it. Editing a message truncates the conversation from here
     * (ai-chat-session-storage-2026-09-23.md); a message the server has not
     * acknowledged yet has neither.
     */
    seq?: number;
    /**
     * The endpoint-table row that answered (an answer; under a bundle, the
     * member that took the turn): the `session` event names it as the turn
     * opens, a stored message carries it as `row_id`.
     */
    rowId?: string;
    /**
     * The row this message is drawn in: the server's id for a stored message,
     * a new one for a message sent here. It stays while the message streams
     * and is numbered, so the row and the panels open in it belong to this
     * message rather than to its position (an edit, or another conversation,
     * puts a different message there).
     */
    rowKey?: string;
}

/**
 * Two-step permission for tools that change files
 * (chat-agent-upgrade-2026-09-20.md): `ask` stops for a click, `full` runs
 * them inside the turn.
 */
export type PermissionMode = 'ask' | 'full';

/** One row of `models.chat.available` of what `fetchStatus` answers (an endpoint-table LLM row; chatApi.generated.ts). */
export type ChatModelOption = ChatModelRow;

/**
 * One step of the model menu's thinking list: off, a depth the admin
 * offered, or on (at the row's own depth) for a row that offers none.
 */
export type ThinkingEffort = 'off' | 'on' | ThinkingLevel;

/** What the model menu needs of the thinking steps (`useChatAgentSettings`). */
export interface ThinkingChoice {
    /** The steps this row offers, shallow to deep; fewer than two = nothing to choose. */
    efforts: ThinkingEffort[];
    /** Null: no depth picked, and the row's own is not one of the steps. */
    effort: ThinkingEffort | null;
    /** The user moved off the row's own (a depth, or off). */
    picked: boolean;
    select: (effort: ThinkingEffort) => void;
    /** Back to the row's own: thinking on, no depth picked. */
    reset: () => void;
}

export type TodoStatus = 'pending' | 'in_progress' | 'completed' | 'cancelled';

export interface TodoItem {
    id: string;
    content: string;
    status: TodoStatus;
    priority?: 'high' | 'medium' | 'low';
}

/** What a `task` sub-agent reported back, kept on its trace item. */
export interface SubagentInfo {
    description: string;
    agent: string;
    model_id: string;
    model_label: string;
    status: 'running' | 'done' | 'error';
    report?: string;
    steps?: number;
    tool_calls?: number;
    error?: string;
    pending?: boolean;
}

export interface SourceItem {
    source_key?: string;
    filename: string;
    uuid: string;
    path?: string | null;
    unit_index?: number | null;
    unit_type?: string | null;
    search_role?: string | null;
    display_role_ja?: string | null;
    caption_provider?: string | null;
    caption_model?: string | null;
    caption_device?: string | null;
    ocr_provider?: string | null;
    ocr_device?: string | null;
    score?: number;
    dense_score?: number;
    lexical_score?: number;
    relevance?: number;
    match_reason?: string | null;
    search_variant?: string | null;
    query_kind?: string | null;
}

/** The file an operation acts on, or the one it produced. */
export interface OperationTarget {
    path?: string;
    [key: string]: unknown;
}

/**
 * An operation waiting for the user's click (an edit, a delete, an MCP
 * call), as the server sent it; executing sends it back as it is.
 */
export interface PendingOperation {
    operation_id?: string;
    kind?: string;
    /** The "always allow" key (operationFollowUp.ts alwaysAllowKey). */
    approval_key?: string;
    target?: OperationTarget;
    /** What the card shows before the click: summary, diff, arguments, warning. */
    preview?: Record<string, unknown>;
    [key: string]: unknown;
}

/** One answer of an `ask_user` card, as the server recorded it (or the screen sent it). */
export interface QuestionAnswerRecord {
    question?: string;
    selected?: string[];
    text?: string;
    /** The place chosen in the app's picker, and why the server could not take it. */
    path?: string;
    path_error?: string;
    answered?: boolean;
}

/** What an executed operation reported. */
export interface OperationResult {
    target?: OperationTarget;
    preview?: Record<string, unknown>;
    [key: string]: unknown;
}

/** One job a call started, as its event lists it (`chat_job` in operations.rs). */
export interface ToolJobFields {
    job_id?: string;
    /** `conversion`, `upscale`, `separation`, `dubbing`. */
    kind?: string;
    /** The file it reads, or the place a generation writes to. */
    source?: string;
    /** The first file it makes. */
    output_name?: string;
    save_to_storage?: boolean;
    [key: string]: unknown;
}

/** Where a file being written stands: its slot in the model's reply, and how far it got. */
export interface ToolDraftInfo {
    index: number;
    lines: number;
    bytes: number;
    target?: string;
}

export interface ToolTraceItem {
    type: 'thinking' | 'assistant_text' | 'tool_start' | 'tool_result' | 'tool_error' | 'subagent' | 'tool_draft';
    tool: string;
    call_id?: string;
    step?: number;
    /** Set on events a `task` sub-agent produced; groups them under one card. */
    agent_id?: string;
    /** `full_access` / `always`: the operation ran without a click. */
    auto_approved?: string;
    subagent?: SubagentInfo;
    children?: ToolTraceItem[];
    label?: string;
    detail?: string;
    content?: string;
    /**
     * On an `assistant_text`: the loop sent this finished-looking reply back
     * to the model instead of using it as the answer, and why
     * (`retryable_error` / `unfinished_work` / `generic_reply`).
     */
    discarded?: string;
    summary?: string;
    error?: string;
    duration_ms?: number;
    source_count?: number;
    file_count?: number;
    unit_count?: number;
    mode?: string;
    job_id?: string;
    source_uuid?: string;
    source_path?: string;
    source_label?: string;
    model_id?: string;
    scale?: number;
    output_filename?: string;
    target_format?: string;
    save_to_storage?: boolean;
    jobs?: ToolJobFields[];
    uploaded?: Array<Record<string, unknown>>;
    uploaded_count?: number;
    pending_operation?: PendingOperation;
    operation_result?: OperationResult;
    operation_status?: 'pending' | 'executing' | 'executed' | 'rejected' | 'error' | 'answered' | 'skipped';
    operation_error?: string;
    /**
     * A question's answers (`ask_user`), one for each question: what was
     * chosen and typed, or `answered: false` for one left blank.
     */
    question_answers?: QuestionAnswerRecord[];
    operation_summary?: string;
    images?: SearchImageItem[];
    /** `run_code`: the Python that ran, so the panel can show it. */
    code?: string;
    /** `run_code` / `video_frames`: pictures it produced, filed in the attachment store. */
    figures?: RunCodeFigure[];
    /** `generate_image` / `generate_music` with `output=chat`: what it filed in the conversation. */
    generated?: RunCodeFigure[];
    /** `create_simulation`: the page it filed in the conversation. */
    simulation?: SimulationRef;
    /** The latest `tool_progress` line of a call still running. */
    progress?: string;
    /**
     * A `tool_draft`: a file the model is still writing the arguments of. The
     * card is replaced by the call's own when it starts
     * (chat-features-2026-10-22.md B).
     */
    draft?: ToolDraftInfo;
    /**
     * A stored item whose long strings the server cut when the conversation
     * opened, and how many characters it left out; the whole item comes from
     * the message's details (chat-history-light-2026-10-23.md).
     */
    abridged?: boolean;
    abridged_chars?: number;
}

/**
 * One file of the conversation a call made (`run_code`'s `/workspace/out`, a
 * generation, what an app's tool handed over): a row pointing at the
 * conversation's files. The bytes never travel in the trace: a trace column
 * over the server's cap is dropped whole, which would lose the whole turn's
 * trace rather than one chart.
 */
export interface RunCodeFigure extends FileRef {
    mime: string;
    size: number;
    /** A still of a video: where in the video it is (seconds). */
    seconds?: number;
    /** The same moment as `M:SS`. */
    label?: string;
}

/** A simulation (`create_simulation`): the page is an attachment, not in the trace. */
export interface SimulationRef {
    id: string;
    title: string;
    size: number;
}

export interface SearchImageItem {
    title?: string;
    image_url: string;
    thumbnail_url: string;
    /** The thumbnail the server fetched and filed in the conversation (`web_search`). */
    thumbnail_id?: string;
    page_url?: string;
    engine?: string;
    category?: string;
}

/**
 * How full the model's window is, for the composer's gauge
 * (chat-context-gauge-2026-09-22.md).
 *
 * `prompt_tokens` is the whole prompt of the *latest* agent step -- system
 * prompt, the history that survived the cap, and every tool result appended
 * so far -- so a new reading replaces the last one instead of adding to it.
 * `context_length` is null on a hosted API, which publishes no window size;
 * the gauge then draws nothing rather than a guessed ring.
 */
export interface ContextUsage {
    promptTokens: number;
    completionTokens: number;
    contextLength: number | null;
    /** Guessed before the step from what is sent; the step's own count replaces it. */
    estimated?: boolean;
}
