// Made from the API's answer types (apps/backend-rs/src/api/response_types.rs)
// by its test `the_frontend_types_are_generated_from_the_answers`. Not to be
// edited: run `RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.

import type { Purpose, ThinkingLevel, ThinkingSupport, ThinkingWire } from './aiSettings.generated';

export type Reach = "unknown" | "up" | "down" | "disabled";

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

export type NativeModelState = { provider: string, model: string, device?: string, binary?: string, };

export type AiModels = { chat: ChatModelState, caption?: CaptionModelState, embedding?: NativeModelState, ocr?: NativeModelState, transcription?: NativeModelState, };

export type FeatureState = { status: string, };

export type WebSearchState = { enabled: boolean, url: string, };

export type ResourcePolicy = { runtime: string, backend: string, preferred_backends: Array<string>, note: string, };

export type StartupBenchmarkItem = { key: string, 
/**
 * Display name when the key is not one the dashboard knows: the LLM
 * items are one per model row, so the row names itself here rather
 * than the frontend keeping a table of ids.
 */
label?: string, enabled: boolean, status: string, binary?: string, backend?: string, duration_ms?: number, metric_label?: string, metric_value?: number, detail?: string, error?: string, 
/**
 * Why the row has no figure when that is not a failure: `off` (the
 * admin switched its benchmark off, `AiEndpoint::benchmark`) or
 * `no_speed` (it answered and said no speed).
 */
reason?: string, 
/**
 * The row is on a hosted API and measured: each run is billed.
 */
billed?: boolean, };

export type StartupBenchmarksSnapshot = { status: string, items: Array<StartupBenchmarkItem>, };

export type AiStatus = { 
/**
 * `online`.
 */
status: string, models: AiModels, 
/**
 * The MCP host's own report (security-review-2026-10-06.md SR-24).
 */
mcp: unknown, photo: FeatureState, 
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
tools: Array<string>, benchmarks?: StartupBenchmarksSnapshot, web_search?: WebSearchState, resource_policy?: ResourcePolicy, };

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

export type RowReach = "this_machine" | "other_node" | "hosted_api";

export type AutoAnswers = { 
/**
 * Whether the model takes images; none when the server does not say.
 */
images: boolean | null, context_length: number | null, 
/**
 * How the model thinks; `unsupported` when the server says nothing of it.
 */
thinking: ThinkingSupport, 
/**
 * The way the server is told, when it shows which.
 */
thinking_wire: ThinkingWire | null, };

export type AiBackendRow = { id: string, service: string, 
/**
 * Where its server is, as its URL tells: a hosted API bills each call
 * and is sent less (SR-25).
 */
reach: RowReach, 
/**
 * What the last background round found of its server.
 */
liveness: Reach, latency_ms?: number, error?: string, busy?: boolean, 
/**
 * Whether its model is in memory, where the server says.
 */
loaded?: boolean, 
/**
 * Whether the dashboard measures it when the admin has not said (the
 * row's `benchmark`).
 */
benchmark_default: boolean, 
/**
 * What the row's server said of its model, as the liveness round last
 * asked it (an LLM row; none before it was asked): the screen shows it
 * beside the fields left to the server.
 */
auto?: AutoAnswers, 
/**
 * What the dashboard's benchmark last found of the row: a figure, why
 * there is none (`reason`, `error`), or whether a run is billed. None
 * before the first round, and for a service the benchmark has no item for.
 */
benchmark?: StartupBenchmarkItem, };

export type ModelKind = "row" | "bundle";

export type AssignableModel = { 
/**
 * What a request names: the row's id or the bundle's name.
 */
id: string, label: string, kind: ModelKind, 
/**
 * Whether it answers now. `unavailable` is never listed.
 */
state: 'up' | 'down' | 'unknown' | 'unavailable', 
/**
 * A row on a hosted API: what is sent to it leaves the network and is
 * billed. Not said of a bundle.
 */
external: boolean, 
/**
 * A row's model.
 */
model?: string, 
/**
 * Whether it takes images, as far as the router says.
 */
images?: boolean, 
/**
 * A bundle's rows the token may use, and how many of them answer.
 */
rows?: number, up?: number, 
/**
 * The uses it can serve: the captions need a model that is not said not to
 * read images.
 */
purposes: Array<Purpose>, };

export type PurposeRows = { purpose: Purpose, models: Array<string>, 
/**
 * The admin assigned it; otherwise the models are its default.
 */
assigned: boolean, };

export type PinnedSetting = { key: string, env: string, };

export type AiRouterServiceStatus = { 
/**
 * `llm`, `embedding`, `whisper`, `ocr`, `faces`, `clip`, `tts`,
 * `separation`, `upscale`, `image-gen`, `music`.
 */
kind: string, 
/**
 * `unavailable`: the token may use no row of it.
 */
state: 'up' | 'down' | 'unknown' | 'unavailable', rows: number, up: number, };

export type EmbeddingIndexStatus = { 
/**
 * `compatible`: the router's embedding is the index's. `unrecorded`: the
 * index holds no vectors yet. `changed`: it is another model, the index
 * and the search do not use it, and the administrator has to index again.
 */
state: 'compatible' | 'unrecorded' | 'changed', 
/**
 * The model of the vectors the index holds.
 */
recorded_model?: string, 
/**
 * The model the router's embedding answers with.
 */
router_model?: string, };

export type AiRouterStatus = { 
/**
 * An address and a token are set. Without them nothing is offered.
 */
configured: boolean, 
/**
 * What the last round found: `up`, `down`, `unknown` (not asked yet) or
 * `disabled` (not set).
 */
reach: Reach, 
/**
 * Why it was not reached: no address of it, which is the operator's.
 */
error?: string, 
/**
 * When it was last asked (ms since the epoch).
 */
checked_at?: number, version?: string, 
/**
 * The name of the token the router knows this app by.
 */
token_name?: string, 
/**
 * Whether the token may use a hosted API (what is sent to it leaves the network).
 */
external_providers?: boolean, 
/**
 * What the token can use, by kind of work. Empty before the router first answered.
 */
services: Array<AiRouterServiceStatus>, 
/**
 * Whether the router's embedding is the model the index holds
 * (`services::index_router`). The handler of the screen sets it: it is
 * the backend's record, not the router's.
 */
embedding?: EmbeddingIndexStatus, };

export type AiBackendsReport = { 
/**
 * Each row of the endpoint table, in its order.
 */
rows: Array<AiBackendRow>, 
/**
 * Where each purpose goes now, the defaults applied: ids of `models`.
 */
purposes: Array<PurposeRows>, 
/**
 * What a purpose can be assigned: AI-Router's LLM rows and bundles, as the
 * token may use them and as the router last said (ai-router-2026-11-01.md
 * C5a). Empty until the router has answered, or when it cannot be reached
 * (`router`): the screen shows what is saved.
 */
models: Array<AssignableModel>, 
/**
 * The settings the environment sets: what the screen saves for them is
 * replaced by the environment's value at the next start.
 */
pinned: Array<PinnedSetting>, 
/**
 * AI-Router, and what its token can use: the AI the app offers is what
 * this says (ai-router-2026-11-01.md C1).
 */
router: AiRouterStatus, };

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
 * The trace, its long strings cut (see [`abridge_trace`]).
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
