// Made from chat/apps/backend-rs/host-contract/src/{chat_api,conversations}.rs and
// apps/backend-rs/contract/src/thinking.rs by the test
// `the_frontend_types_are_generated_from_the_chat_host_answers`. Not to be edited: in
// chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.

export type ThinkingSupport = "toggle" | "always" | "none";

export type ThinkingLevel = "minimal" | "low" | "medium" | "high" | "xhigh" | "max";

export type ChatModelKind = "row" | "bundle";

export type ChatModelRow = { id: string, label: string, 
/**
 * A bundle's entry takes the kind's name, `bundle`, for its provider.
 */
provider: string, 
/**
 * A bundle's: its first available member's model.
 */
model: string, 
/**
 * A bundle's: empty (its members are on groups of their own).
 */
group: string, kind: ChatModelKind, 
/**
 * A bundle's members, by row id, in the order they are tried; empty
 * for a row.
 */
members: Array<string>, 
/**
 * Checked for the RAG index's captions.
 */
caption: boolean, chat_default: boolean, 
/**
 * Whether the row's server answered the last round; null is not asked
 * yet. A row whose server was found down is not listed at all
 * (`chat_model_rows`).
 */
reachable: boolean | null, 
/**
 * How the model thinks (chat-features-2026-10-22.md T): the row's own
 * setting, else what its server said. The chat offers "off" for a
 * `toggle` row only; null is not asked yet.
 */
thinking: ThinkingSupport | null, 
/**
 * The depths the user may choose from on this row (the admin's list,
 * where a depth is sent at all); empty = the user does not choose.
 */
thinking_levels: Array<ThinkingLevel>, 
/**
 * The row's own depth, when it is one of `thinking_levels`: the chat
 * checks it until the user picks one. Null: the server's default, or
 * not one of the choices.
 */
thinking_level: ThinkingLevel | null, 
/**
 * Whether the model takes images (its server, else the row); null is
 * not asked yet.
 */
images: boolean | null, 
/**
 * The window the admin wrote on the row, in tokens (the gauge's own
 * answer is the server's, while the call runs); null where none is
 * written. A bundle's: the shortest of its members', null when one of
 * them has none.
 */
context_length: number | null, 
/**
 * Where the row's server is: an admin's only (SR-51).
 */
url?: string, };

export type ChatModelState = { provider: string, model: string, 
/**
 * Where the default row's server is: the admin's.
 */
base_url?: string, id?: string, label?: string, group?: string, available: Array<ChatModelRow>, };

export type CaptionModelRow = { id: string, label: string, provider: string, model: string, url: string, group: string, };

export type CaptionModelState = { provider: string, model: string, base_url?: string, selected: Array<CaptionModelRow>, };

export type AiModels = { chat: ChatModelState, caption?: CaptionModelState, };

export type FeatureState = { status: string, };

export type AiStatus = { 
/**
 * `online`.
 */
status: string, models: AiModels, photo: FeatureState, 
/**
 * Whether the composer's microphone can be used: voice input is on and
 * the whisper service was not found down (chat-media-input-2026-10-24.md).
 * Whether the page is a secure context is the browser's to say.
 */
voice_input: boolean, 
/**
 * Whether answers can be read aloud: a `tts` row answers. With
 * `voice_input`, what opens the spoken conversation
 * (ai-feature-availability-2026-10-27.md).
 */
speech_output: boolean, 
/**
 * The built-in tools the chat is given now, in the table's order: the
 * sections of "what the chat can do" (an engine that does not answer
 * takes its tool off both).
 */
tools: Array<string>, };

export type VoiceTranscript = { text: string, 
/**
 * The language whisper heard, as it names it (`ja`, `en`); empty when it did not say.
 */
language: string, };

export type ChatPreferences = { 
/**
 * Empty: none.
 */
custom_instructions: string, 
/**
 * Off: the admin took the feature out, and no turn uses them.
 */
enabled: boolean, max_chars: number, 
/**
 * What the model is given for them, after the rules (empty for none).
 */
prompt_section: string, };

export type ChatPreferencesUpdate = { custom_instructions: string, };

export type ChatSession = { id: string, title: string, title_overridden: boolean, model_id: string | null, pinned: boolean, last_prompt_tokens: number | null, last_context_length: number | null, created_at: number, updated_at: number, message_count: number, 
/**
 * First line of the newest visible message, for the list's subtitle.
 */
preview: string | null, };

export type MessageRole = "user" | "assistant" | "system";

export type MessageStatus = "complete" | "streaming" | "stopped" | "error";

export type ChatAttachmentRow = { id: string, position: number, kind: string, name: string, mime: string, size: number, truncated: boolean, 
/**
 * The opening of a text attachment, for the chip in the bubble.
 */
preview: string | null, };

export type MessageView = { id: string, seq: number, role: MessageRole, content: string, 
/**
 * How long the thinking was (0 when there was none). Its text comes
 * from `details?part=thinking`.
 */
thinking_chars: number, 
/**
 * The thinking's last line, for the folded card.
 */
thinking_tail: string | null, 
/**
 * The trace, its long strings cut.
 */
tool_trace: Array<Record<string, unknown>> | null, sources: Array<Record<string, unknown>> | null, presented_files: Array<Record<string, unknown>> | null, todos: Array<Record<string, unknown>> | null, status: MessageStatus, created_at: number, updated_at: number, 
/**
 * The endpoint-table row that answered (an assistant message); under a
 * bundle, the member that took the turn.
 */
row_id?: string, attachments: Array<ChatAttachmentRow>, };

export type SessionDetailResponse = { 
/**
 * Oldest first. The newest page, or the page before `before`.
 */
messages: Array<MessageView>, 
/**
 * Older messages remain: ask again with `before` = the first one's id.
 */
has_more: boolean, id: string, title: string, title_overridden: boolean, model_id: string | null, pinned: boolean, last_prompt_tokens: number | null, last_context_length: number | null, created_at: number, updated_at: number, message_count: number, 
/**
 * First line of the newest visible message, for the list's subtitle.
 */
preview: string | null, };

export type MessageDetails = { 
/**
 * `part=thinking`: the first `MAX_THINKING_CHARS` the server kept;
 * `thinking_chars` says how long it was in all.
 */
thinking?: string, thinking_chars?: number, 
/**
 * `part=trace`.
 */
tool_trace: Array<Record<string, unknown>>, };
