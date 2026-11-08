// Made from chat/apps/backend-rs/host-contract/src/capabilities.rs by its test
// `the_frontend_types_are_generated_from_the_capabilities`. Not to be edited: in
// chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.

import type { ThinkingLevel, ThinkingSupport } from './chatApi.generated';

export type ServerInfo = { name: string, version: string, };

export type TokenInfo = { 
/**
 * An app's token: its id and name. Not said to a short token.
 */
id?: string, name?: string, 
/**
 * Turns the token starts in a minute, all its end users together.
 */
rate_per_minute: number, 
/**
 * Turns of the token at once, and of one end user of it.
 */
concurrency: number, concurrency_per_user: number, 
/**
 * What the token keeps of the chat's files, all its end users together,
 * and one end user (bytes; 0 is none), and for how long.
 */
files_bytes: number, files_bytes_per_user: number, files_ttl_seconds: number, 
/**
 * The largest file one upload may be (bytes).
 */
max_file_bytes: number, 
/**
 * An app's token: the short tokens one end user may hold at once.
 */
session_tokens_per_user?: number, 
/**
 * Whether a turn may run what asks first without a click
 * (`approval_mode: full`, `always_allow`).
 */
skip_confirmation: boolean, };

export type ShortInfo = { end_user: string, expires_at: number, };

export type ConnectionState = "up" | "down" | "unknown" | "refused" | "unavailable";

export type RouterInfo = { state: ConnectionState, 
/**
 * When it last answered (milliseconds since the epoch).
 */
checked_at?: number, };

export type ConnectionKind = "ai_router" | "openai" | "anthropic";

export type ConnectionInfo = { name: string, kind: ConnectionKind, state: ConnectionState, 
/**
 * When it last answered (milliseconds since the epoch).
 */
checked_at?: number, };

export type RowKind = "row" | "bundle";

export type RowState = "up" | "down" | "unknown";

export type RowInfo = { 
/**
 * The row's one value, `<connection>/<name>`: what a card and an
 * approval name it by.
 */
id: string, 
/**
 * What a turn's `model` names it by (the first of the token's connections
 * that has the name is the one called).
 */
name: string, connection: string, 
/**
 * What a menu shows: the label the operator gave it, else its name.
 */
label: string, kind: RowKind, state: RowState, 
/**
 * What it is sent may leave the operator's network (a hosted API).
 */
external: boolean, 
/**
 * What it offers, as its server or its row says (AI-Router's answer for
 * its rows, `llm-wire`'s rule for an external API's). Absent: not known.
 */
context_length?: number, images?: boolean, thinking?: ThinkingSupport, 
/**
 * The depths a turn may choose from; absent: it does not choose.
 */
thinking_levels?: Array<ThinkingLevel>, tools?: boolean, };

export type RouterService = "whisper" | "upscale" | "separation" | "image-gen" | "music" | "search";

export type ServiceState = "up" | "down" | "unknown" | "unavailable";

export type ServiceInfo = { kind: RouterService, state: ServiceState, };

export type ToolsInfo = { 
/**
 * The built-in providers, on or off, and the MCP servers' (`mcp:<server>`)
 * the token may use: the token's step and a short token's narrowing.
 */
providers: { [key in string]: boolean }, 
/**
 * The tools the token (or the short token) switched off by name.
 */
off: Array<string>, 
/**
 * The built-in tools a turn of the token is offered now, the request's
 * `builtin` aside: the machine's switches, what AI-Router said of the
 * services a tool calls, the token and the short token all let it. An MCP
 * server's tools are named as its last list said. `task` is here when a turn
 * on some model of the token's is offered it: whether one is depends on the
 * rows of its model's connection.
 */
names: Array<string>, };

export type Capabilities = { server: ServerInfo, token: TokenInfo, 
/**
 * A short token's: whom it is for and when it ends. None for an app's token.
 */
short?: ShortInfo, 
/**
 * AI-Router, as the chat server last heard it for the AI-Router token bound
 * to the chat token. None when the token's turns cannot use it at all (no
 * connection to it and no tool of its services).
 */
router?: RouterInfo, 
/**
 * The connections the token's turns call a model through, in the order a
 * turn's `model` is looked for in them.
 */
connections: Array<ConnectionInfo>, 
/**
 * The models of those connections, in the same order: AI-Router's rows and
 * bundles as AI-Router last said, an external API's as the file names them.
 */
rows: Array<RowInfo>, 
/**
 * AI-Router's services the token's tools call (only those), as AI-Router
 * last said.
 */
services: Array<ServiceInfo>, tools: ToolsInfo, 
/**
 * The MCP servers of the machine the token's turns may use.
 */
mcp_servers: Array<string>, };
