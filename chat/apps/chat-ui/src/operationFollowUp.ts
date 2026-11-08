/**
 * Approval cards: how one was answered, and what a card shows.
 *
 * What the model is told after an answer is built by the server from what it
 * ran (`ai_chat/followup.rs`, security-review-fixes-2026-10-07.md SC-56). The
 * client names the card and the outcome only: the text it used to send was
 * stored as a `system` message, results and all.
 */

import { HOST_TOOL_KIND } from './cardPreview';

/**
 * How a card was answered: an operation's `approved` / `rejected` / `error`;
 * a question's (`ask_user`) `answered` on its card, or `skipped` by a message
 * sent from the composer while it was open.
 */
export type OperationOutcome = 'approved' | 'rejected' | 'error' | 'answered' | 'skipped';

/**
 * How the user answered one question of an `ask_user` card: the options
 * chosen (their labels), what was typed, and the place chosen in the
 * app's picker for a question that asks for one.
 */
export type QuestionAnswer = { selected: string[]; text: string; path?: string };

/** The `operation_followup` of a turn's request (`ChatTurnRequest`): which card, how it went, and a question's answers. */
export type OperationFollowUp = { operation_id: string; outcome: OperationOutcome; answers?: QuestionAnswer[] };

/**
 * What "always allow" on a card remembers: the server's `approval_key` (an
 * MCP call's server and tool), else the kind (security-review-2026-10-06.md
 * SR-66). '' when there is nothing to remember: a bare `mcp_call` would let
 * one click allow every tool of every MCP server, a bare `host_tool` every
 * tool of every app, and the server ignores both.
 */
export const alwaysAllowKey = (operation: Record<string, unknown> | undefined): string => {
    const key = typeof operation?.approval_key === 'string' ? operation.approval_key.trim() : '';
    if (key) return key;
    const kind = typeof operation?.kind === 'string' ? operation.kind.trim() : '';
    return kind === 'mcp_call' || kind === HOST_TOOL_KIND ? '' : kind;
};

/**
 * The kinds whose "always allow" key has a model row in it (`read_tool:<rows>:<tool>`,
 * `web_search:<rows>`, `task_delegate:<rows>`, and an app's reading tool's
 * `host_read:<rows>:<app>:<key>`): a read, a search and a delegation are the
 * user's to allow for the row that gets the result
 * (security-review-fixes-2026-10-10.md SD-73). An app's other tools
 * (`host:<app>:<key>`) are its action, the same on every row.
 */
const ROW_SCOPED_KEY_PREFIXES = ['read_tool:', 'web_search:', 'task_delegate:', 'host_read:'];

/**
 * Whether `key` is for a row: it counts only in the conversation and on the
 * model it was given in, so a click for one row is not still there for the
 * next. The keys of other kinds (a write, an MCP tool) are the user's to keep
 * for the tab, as before.
 */
export const isRowScopedKey = (key: string): boolean => ROW_SCOPED_KEY_PREFIXES.some((prefix) => key.startsWith(prefix));

/** One "always allow" click: its key, and for a row's key where it was given (`<conversation>|<model row>`). */
export type AlwaysAllowGrant = { key: string; scope: string | null };

/** The keys that count in `scope` (the conversation and model on screen). */
export const keysInScope = (grants: readonly AlwaysAllowGrant[], scope: string): string[] => (
    grants.filter((grant) => grant.scope === null || grant.scope === scope).map((grant) => grant.key)
);

/** Lines and characters a card's arguments show before "show all". */
const ARGUMENT_PREVIEW_LINES = 8;
export const ARGUMENT_PREVIEW_CHARS = 800;

/**
 * The collapsed view of a card's arguments (security-review-2026-10-06.md
 * SR-26), or null when the text is short enough to show whole. Cut at the
 * first of ARGUMENT_PREVIEW_LINES lines and ARGUMENT_PREVIEW_CHARS characters,
 * and it says how much is left, so a long value cannot hide past the edge.
 */
export const collapsedArguments = (text: string): string | null => {
    const lines = text.split('\n');
    if (lines.length <= ARGUMENT_PREVIEW_LINES && text.length <= ARGUMENT_PREVIEW_CHARS) return null;
    const head = lines.slice(0, ARGUMENT_PREVIEW_LINES).join('\n').slice(0, ARGUMENT_PREVIEW_CHARS);
    return `${head}\n… (+${text.length - head.length})`;
};
