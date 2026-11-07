// Made from chat/apps/backend-rs/harness/src/wire.rs and apps/backend-rs/router/src/turns/wire.rs by the test
// `the_frontend_types_are_generated_from_the_turn_wire`. Not to be edited:
// run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-router -- the_frontend_types` and commit it.

import type { LeaseClass } from './arbiter.generated';
import type { ApprovalCard, HostToolCall, HostToolOutcome, HostToolSpec } from './hostTools.generated';
import type { ThinkingLevel } from './aiSettings.generated';

// ---- What the loop makes (the screen of an app that runs the loop itself reads these as they are).

export type ToolEventKind = "tool_result" | "tool_error";

export type ToolResultFields = { type: ToolEventKind, tool: string, call_id: string, step: number, content: string, summary?: string, error?: string, retryable?: boolean, detail?: string, duration_ms?: number, source_count?: number, file_count?: number, unit_count?: number, mode?: string, sources?: Array<unknown>, images?: Array<unknown>, pending_operation?: unknown, 
/**
 * Set when the pending operation ran without the user's click:
 * `full_access` or `always` (chat-agent-upgrade-2026-09-20.md).
 */
auto_approved?: string, operation_result?: unknown, raw?: unknown, 
/**
 * A sub-agent's call carries the sub-agent's id and name (`tag_agent`).
 */
agent_id?: string, agent_label?: string, };

export type ToolResult = ToolResultFields & Partial<JobPayload & UploadsPayload & CodePayload & FramesPayload & PresentedPayload & SimulationPayload & GeneratedPayload>;

export type JobPayload = { source_uuid?: string, source_path?: string, source_label?: string, model_id?: string, scale?: number, target_format?: string, save_to_storage?: boolean, output_filename?: string, 
/**
 * The first job's id, which the trace's card follows (an upscale's
 * progress).
 */
job_id?: string, jobs: Array<unknown>, };

export type UploadsPayload = { uploaded: Array<unknown>, uploaded_count: number, };

export type CodePayload = { 
/**
 * The code `run_code` ran, so the screen can show what was executed.
 */
code: string, 
/**
 * Pictures it drew, as rows pointing at the conversation's attachment
 * store. The bytes never ride in the trace: a JSON column over
 * `MAX_JSON_CHARS` is dropped whole on the way into SQLite.
 */
figures: Array<unknown>, 
/**
 * Whether its outputs go to storage (a card asks), when they were
 * asked to.
 */
save_to_storage?: boolean, };

export type FramesPayload = { figures: Array<unknown>, };

export type PresentedPayload = { presented_files: Array<unknown>, };

export type SimulationPayload = { 
/**
 * `id`, `title`, `size` of the page the conversation holds.
 */
simulation: unknown, };

export type GeneratedPayload = { generated: Array<unknown>, };

export type UsageReading = { prompt_tokens: number, completion_tokens: number, context_length: number | null, };

export type CameraWords = { id: string, words: string, };

export type LoopEvent = { "type": "token", content: string, } | { "type": "draft_token", content: string, step?: number, } | { "type": "thinking", content: string, step?: number, } | { "type": "tool_draft", 
/**
 * The call's slot in the reply.
 */
index: number, tool: string, lines: number, bytes: number, 
/**
 * The file, once its name has been read in full.
 */
target?: string, step?: number, } | { "type": "tool_start", tool: string, 
/**
 * The name the screen shows.
 */
label: string, 
/**
 * The arguments, shortened for the card.
 */
detail: string, call_id: string, step: number, 
/**
 * A sub-agent's call carries the sub-agent's id and name
 * (`tag_agent`).
 */
agent_id?: string, agent_label?: string, } | { "type": "assistant_text", content: string, step: number, discarded?: string, } | { "type": "context", step?: number, prompt_tokens: number, completion_tokens: number, 
/**
 * None: no ring is drawn, rather than a guessed one.
 */
context_length: number | null, estimated?: boolean, } | { "type": "todo", 
/**
 * `id`, `content`, `status` (`pending`, `in_progress`, `completed`,
 * `cancelled`) and `priority` (`high`, `medium`, `low`) of each.
 */
items: Array<unknown>, step: number, call_id: string, } | { "type": "status", 
/**
 * `slot_wait`, `inference`, `model_loading`, `model_downloading`,
 * `transcribing`.
 */
stage: string, 
/**
 * `slot_wait`: how many calls are ahead.
 */
ahead?: number, 
/**
 * `model_downloading`: the pulled blob's bytes.
 */
completed?: number, total?: number, detail?: string, } | { "type": "subagent_start", agent_id: string, description: string, agent: string, model_id: string, model_label: string, group: string, step: number, call_id: string, } | { "type": "subagent_done", agent_id: string, description: string, agent: string, model_id: string, model_label: string, report: string, steps: number, tool_calls: number, error: string | null, 
/**
 * It stopped on a card the user has to answer.
 */
pending: boolean, duration_ms: number, step: number, call_id: string, } | { "type": "tool_progress", call_id: string, message: string, } | { "type": "session", session_id: string, user_seq?: number, assistant_seq?: number, 
/**
 * The row that answers.
 */
row_id?: string, title?: string, 
/**
 * What a camera frame showed, under the marker's id.
 */
camera?: CameraWords, } | { "type": "metadata", phase: string, sources: Array<unknown>, presented_files: Array<unknown>, context_usage: UsageReading | null, } | { "type": "done" };

/** Everything the loop makes: a tool's result and the other events. */
export type ScreenEvent = LoopEvent | ToolResult;

// ---- What AI-Router sends of a turn (`GET /v1/turns/{id}/stream`).

export type Question = { question: string, 
/**
 * A short heading for the card (`形式`, `保存先`).
 */
header?: string, 
/**
 * None: the free text is the answer.
 */
options?: Array<QuestionOption>, multi_select?: boolean, 
/**
 * The answer is a place in storage, chosen from the folder tree.
 */
pick?: Pick, };

export type QuestionOption = { label: string, description?: string, };

export type Pick = "folder" | "file";

export type QuestionAnswer = { selected: Array<string>, text: string, path: string, };

export type FileObject = { id: string, 
/**
 * Always `file`.
 */
object: "file", bytes: number, created_at: number, expires_at: number, filename: string, 
/**
 * `input` (the caller's upload) or `output` (what a job or a tool made).
 */
purpose: "input" | "output", mime_type: string, 
/**
 * `audio`, `video`, `image` or `text`.
 */
kind: string, sha256: string, };

export type TurnStatus = "done" | "stopped" | "waiting_approval" | "waiting_answer" | "failed";

export type OperationStatus = "executed" | "failed";

export type TurnEvent = { "type": "turn_started", turn_id: string, model: string, row: string, class: LeaseClass, } | { "type": "content", content: string, step?: number, } | { "type": "host_tool_call" } & HostToolCall | { "type": "approval_required", operation_id: string, kind: string, approval_key: string, card: ApprovalCard, } | { "type": "ask_user", operation_id: string, questions: Array<Question>, card: ApprovalCard, } | { "type": "operation_done", operation_id: string, status: OperationStatus, error?: string, } | { "type": "files", files: Array<FileObject>, not_kept: Array<string>, } | { "type": "error", code: string, message: string, } | { "type": "turn_end", status: TurnStatus, answer: string, thinking: string, 
/**
 * What this turn adds to what the model reads next time, in the order
 * it read it (user message, calls with their thinking signatures,
 * results, the answer). Kept and sent back as it is.
 */
transcript_append: Array<unknown>, 
/**
 * The cards that wait for an answer.
 */
operations: Array<string>, sources: Array<unknown>, presented_files: Array<unknown>, todos: Array<unknown>, context_usage: UsageReading | null, 
/**
 * The row that answered.
 */
row: string, };

export type ToolEndKind = "tool_end";

export type ToolEndFields = { type: ToolEndKind, ok: boolean, tool: string, call_id: string, step: number, content: string, summary?: string, error?: string, retryable?: boolean, detail?: string, duration_ms?: number, source_count?: number, file_count?: number, unit_count?: number, mode?: string, sources?: Array<unknown>, images?: Array<unknown>, auto_approved?: string, operation_result?: unknown, raw?: unknown, agent_id?: string, agent_label?: string, };

export type ToolEnd = ToolEndFields & Partial<JobPayload & UploadsPayload & CodePayload & FramesPayload & PresentedPayload & SimulationPayload & GeneratedPayload>;

/** An event of the stream, but for the number every one has. The loop's `tool_result` and `tool_error`, `draft_token` and `token` are `tool_end` and `content` here, and `metadata`, `done`, `session` and `tool_progress` are not sent. */
export type TurnStreamEvent = (
    | TurnEvent
    | ToolEnd
    | Extract<LoopEvent, { type: 'thinking' | 'tool_draft' | 'tool_start' | 'assistant_text' | 'context' | 'todo' | 'status' | 'subagent_start' | 'subagent_done' }>
) & { seq: number };

// ---- What a caller sends.

export type AppRules = { 
/**
 * The first sentence: who the assistant is. Left out, the router's own.
 */
identity?: string, 
/**
 * Lines (without their dash) among the rules of the tools.
 */
rules: Array<string>, 
/**
 * Lines with the warnings about untrusted data.
 */
cautions: Array<string>, 
/**
 * Lines in the prompt of a task's child.
 */
child_rules: Array<string>, };

export type Input = { text?: string, 
/**
 * Ids of files kept for the token (`/v1/files`).
 */
files?: Array<string>, };

export type Decision = { operation_id: string, 
/**
 * `approved`, `rejected`, `answered` or `skipped`.
 */
outcome: 'approved' | 'rejected' | 'answered' | 'skipped', 
/**
 * A question's answers, one for each of its questions.
 */
answers?: Array<QuestionAnswer>, };

export type TurnBody = { 
/**
 * A row's id or a bundle's name.
 */
model: string, 
/**
 * What the turns before this one added (`transcript_append`), in order,
 * as the caller kept them. Sent back as they came.
 */
messages?: Array<unknown>, input?: Input, 
/**
 * The caller's tools.
 */
tools?: Array<HostToolSpec>, 
/**
 * Which built-in tools this turn may use, within what the token allows:
 * providers (`builtin:web`, `mcp:<server>`) and tool names. Not given: all
 * the token allows. An empty list: none.
 */
builtin?: Array<string>, 
/**
 * `ask` (the default) or `full`.
 */
approval_mode?: 'ask' | 'full', 
/**
 * The approval keys the user answered "always allow" for.
 */
always_allow?: Array<string>, 
/**
 * The app's instructions to the model: they stand where the user's own
 * instructions do, below the rules.
 */
instructions?: string, 
/**
 * The app's rules (who the assistant is, how its tools are used): among
 * the turn's own rules, above `instructions`.
 */
app_prompt?: AppRules, 
/**
 * Who the turn is for, in the caller's words: the cards and the turn's
 * fairness are kept apart for each.
 */
end_user?: string, language?: 'ja' | 'en', 
/**
 * The class: `interactive` or `user_job` (`batch` is refused).
 */
priority?: 'interactive' | 'user_job', thinking?: boolean, thinking_level?: ThinkingLevel, 
/**
 * How the user answered the card that stopped the turn before (only in a
 * decision).
 */
decision?: Decision, };

export type HostResult = { call_id: string, outcome: HostToolOutcome, };

export type HostResultAnswer = { turn_id: string, call_id: string, 
/**
 * Always `true`: a call that was not waiting is a 404.
 */
accepted: boolean, };

export type StopAnswer = { turn_id: string, 
/**
 * Whether the turn was running (it had ended already when not).
 */
stopped: boolean, };

export type Narrowing = { models?: Array<string>, services?: Array<string>, external_providers?: boolean, max_class?: LeaseClass, 
/**
 * How many calls of each class at once, for the classes it names (the
 * token's own for the others).
 */
concurrency?: { interactive?: number, user_job?: number, batch?: number }, 
/**
 * The built-in providers it keeps (`builtin:web`); the others go.
 */
tools?: Array<string>, mcp_servers?: Array<string>, files_bytes?: number, files_ttl_seconds?: number, rate_per_minute?: number, 
/**
 * The origins a page may call from with this token: some of the token's own, which a short token has all of
 * otherwise (`[]` for none).
 */
cors_origins?: Array<string>, 
/**
 * Whether the short token's holder may skip confirmation (`full`,
 * `always_allow`): the token's own unless `false` is said here (a short token
 * for a screen the app does not trust with it). `true` is never more than the
 * token has.
 */
skip_confirmation?: boolean, };

export type SessionTokenRequest = { end_user: string, ttl_seconds?: number, narrow?: Narrowing, };

export type SessionTokenResponse = { 
/**
 * The short token (`airs_…`), to give to the user's screen.
 */
token: string, end_user: string, 
/**
 * When it ends, in seconds since the epoch.
 */
expires_at: number, ttl_seconds: number, };
