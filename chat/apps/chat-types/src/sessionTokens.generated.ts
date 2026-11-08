// Made from chat/apps/backend-rs/server/src/session_tokens.rs by the test
// `the_frontend_types_of_the_short_tokens_are_generated`. Not to be edited: in
// chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-chat-server --lib -- the_frontend_types_of_the_short_tokens` and commit it.

export type Narrowing = { 
/**
 * The token's connections it keeps (in the token's order).
 */
connections?: Array<string>, 
/**
 * The built-in tools, as the token's `tools` is written (`ToolGrant`): a
 * built-in provider it does not name is off.
 */
tools?: { providers?: { [key in string]?: boolean }, tools?: { [key in string]?: boolean } }, 
/**
 * The token's MCP servers it keeps.
 */
mcp_servers?: Array<string>, 
/**
 * Whether the holder may have a turn run what asks first without a click:
 * `true` only for a token that may.
 */
skip_confirmation?: boolean, 
/**
 * What the end user may keep of the chat's files, in bytes: no more than the
 * token gives one end user (`files_bytes_per_user`).
 */
files_bytes?: number, 
/**
 * How long a file the end user keeps is kept: no longer than the token's, and
 * a second at least.
 */
files_ttl_seconds?: number, 
/**
 * The token's origins (`cors_origins`) a page may call from with it (`[]`: none).
 */
cors_origins?: Array<string>, 
/**
 * How many turns of the end user's may run at once: no more than the token
 * lets one end user (`concurrency_per_user`), and one at least.
 */
concurrency_per_user?: number, };

export type SessionTokenRequest = { 
/**
 * The end user it is for: the app's name of the user, in the one form every
 * place keeps it in (`tokens::end_user_name`).
 */
end_user: string, 
/**
 * How long it lasts: 1 to 86,400 seconds (one hour when not said).
 */
ttl_seconds?: number, narrow?: Narrowing, };

export type SessionTokenResponse = { 
/**
 * The short token (`aics_…`), to give to the user's screen.
 */
token: string, 
/**
 * Its id, to revoke it by (`DELETE /v1/session-tokens/{id}`).
 */
id: string, end_user: string, 
/**
 * When it ends, in seconds since the epoch.
 */
expires_at: number, ttl_seconds: number, };

export type SessionTokensRevoked = { revoked: number, };
