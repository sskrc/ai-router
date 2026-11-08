//! Short tokens (chat-product-split-2026-11-07.md section 3, C5): a token for one
//! end user of an app, that lasts a while and can do no more than the token
//! that made it. Copied from AI-Router's (`router/src/session_tokens.rs`) and
//! made the chat's.
//!
//! The app's server asks for one (`POST /v1/session-tokens`) with its own token
//! and hands it to the user's screen, which then calls the chat server itself
//! (`Authorization: Bearer aics_…`): the app's token never leaves its server.
//!
//! - **What it is.** The claims (its own id, the token it stands on, the end
//!   user, when it ends, the generation of the key, how much narrower it is),
//!   signed with HMAC-SHA256 under a key the server keeps in `chat.db` and
//!   nowhere else. The whole token but its tag is what is signed, so no part of
//!   it (the version, the end, the user) can be changed. Its form is fixed: one
//!   prefix, one version, one algorithm, and nothing in the token says which:
//!   there is no algorithm to choose, so none can be swapped in.
//! - **What makes it live.** A row of it in `chat.db` (`session_tokens`), made
//!   with it: revoking it (or every one of an end user's) removes the row, and the
//!   token is refused at its next request. The rows are what the count of an end
//!   user's short tokens is (`session_tokens_per_user`), counted in the transaction
//!   that makes one, so two made at once do not pass it.
//! - **What it stands on.** Each request looks again at the token it stands on:
//!   revoked, and every short token of it is refused; given a narrower policy, a
//!   short token that asked for more than the token has now is refused, and the
//!   others are narrowed from the token as it is now.
//! - **The key.** 32 random bytes, made when it is first wanted (the first of two
//!   processes that make it at once wins, and both use that one), kept as the
//!   secret `short_token_key` of `chat.db` with its generation. What signs is a
//!   key derived from it for this use alone (HKDF-SHA256), so no other secret of
//!   the server's is ever the key that signs, nor this one another's. Rotating it
//!   (`ai_chat token rotate-session-key`) makes a new one and moves the generation
//!   on: every short token made before is refused from the next request, with no
//!   time of grace (a rotation is for a key that leaked, or to end every screen's
//!   tokens at once).
//! - **Where it is checked.** In the token layer only (`api::authenticate`): the
//!   handlers are given what it stands for (`TokenRecord::short`, and the narrowed
//!   policy) and never look at a token themselves (`guards.rs`).
//! - **What it may not do.** Make another short token, or revoke one: only a
//!   token an admin made may (`403 session_token_not_allowed`).
//!
//! Neither the token, nor the key, nor a claim is logged; an error says a code.

use crate::api::{ApiError, AppState, Principal};
use crate::db::Db;
use crate::error::Result;
use crate::policy::Policy;
use crate::tokens::{self, ShortToken, TokenRecord};
use crate::util::now_ms;
use ai_harness::tool_policy::ToolGrant;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// What a short token starts with: `aics_`, never an admin's token's `aic_`.
pub const PREFIX: &str = "aics_";
/// The form of the token this build makes and reads: `aics_1.<claims>.<tag>`.
/// A token of another form is not read.
const VERSION: &str = "1";
/// The longest a short token may be: its claims are in it.
pub const MAX_CHARS: usize = 4096;
/// The longest a short token may last, and how long it does when it is not told.
pub const MAX_TTL_SECONDS: u64 = 24 * 60 * 60;
pub const DEFAULT_TTL_SECONDS: u64 = 60 * 60;
/// How long the row of a short token is kept after its end, in milliseconds. The
/// token is refused from its end; its row is what tells a turn it began (and that
/// runs on past the end) whether it was revoked since (`still_holds`): revoking
/// removes the row, the sweep only after this. A turn begun with a short token
/// lasts no longer than this past the token's end.
pub const KEPT_AFTER_END_MS: i64 = 24 * 60 * 60 * 1000;

/// The secret of `chat.db` the signing key is derived from.
const KEY_SECRET: &str = "short_token_key";
/// What the signing key is derived for (HKDF's `info`): this use, in this form.
const KEY_USE: &[u8] = b"ai-chat short token signing, form 1";
/// HKDF's salt for the server's secrets.
const KEY_SALT: &[u8] = b"ai-chat secrets";
/// Bytes of a key and of a tag (HMAC-SHA256).
const KEY_BYTES: usize = 32;

/// How a short token is narrower than the token it stands on (step 3 of the
/// steps of section 3, and the rest of what a page may be given). What it does
/// not say is the token's own, but `skip_confirmation`, which is off unless it
/// says otherwise (the token a page holds does not skip a click unless the app
/// says so). Every entry has to be inside what the token has: one that is not is
/// refused (`narrowing_widens`), never read as narrower.
///
/// The token's counts (`rate_per_minute`, `concurrency`) are not narrowed: a
/// short token's turns are counted among its token's. One end user's turns at
/// once (`concurrency_per_user`) may be.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct Narrowing {
    /// The token's connections it keeps (in the token's order).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<String>>,
    /// The built-in tools, as the token's `tools` is written (`ToolGrant`): a
    /// built-in provider it does not name is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "{ providers?: { [key in string]?: boolean }, tools?: { [key in string]?: boolean } }"))]
    pub tools: Option<ToolGrant>,
    /// The token's MCP servers it keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<String>>,
    /// Whether the holder may have a turn run what asks first without a click:
    /// `true` only for a token that may.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_confirmation: Option<bool>,
    /// What the end user may keep of the chat's files, in bytes: no more than the
    /// token gives one end user (`files_bytes_per_user`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_bytes: Option<u64>,
    /// How long a file the end user keeps is kept: no longer than the token's, and
    /// a second at least.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_ttl_seconds: Option<u64>,
    /// The token's origins (`cors_origins`) a page may call from with it (`[]`: none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cors_origins: Option<Vec<String>>,
    /// How many turns of the end user's may run at once: no more than the token
    /// lets one end user (`concurrency_per_user`), and one at least.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_per_user: Option<u32>,
}

/// A narrowing that asks for what the token has not got, by the field it asks
/// in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widens(pub &'static str);

impl Narrowing {
    /// What is wrong with it as a narrowing, whatever the token: a grant that
    /// names no provider or tool, a time of nothing.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = self.tools.as_ref().map(|grant| grant.problems("narrow.tools")).unwrap_or_default();
        if self.files_ttl_seconds == Some(0) {
            problems.push("narrow.files_ttl_seconds: 0 would keep no file".to_string());
        }
        if self.concurrency_per_user == Some(0) {
            problems.push("narrow.concurrency_per_user: 0 would refuse every turn".to_string());
        }
        problems
    }
}

/// The subset of `parent` that `kept` names, in `parent`'s order: `Err` when it
/// names one that `parent` has not got.
fn kept_of(parent: &[String], kept: &[String], field: &'static str) -> std::result::Result<Vec<String>, Widens> {
    if kept.iter().any(|entry| !parent.contains(entry)) {
        return Err(Widens(field));
    }
    Ok(parent.iter().filter(|entry| kept.contains(entry)).cloned().collect())
}

/// `parent` made narrower by `narrowing`: what a short token may do. `Err` for
/// the first field that asks for more than `parent` has. The one place it is
/// decided, when a short token is made and at each of its requests.
pub fn narrow(parent: &Policy, narrowing: &Narrowing) -> std::result::Result<Policy, Widens> {
    let mut policy = parent.clone();
    // A short token never reads or changes what the server holds.
    policy.admin = false;
    policy.skip_confirmation = match narrowing.skip_confirmation {
        Some(true) if !parent.skip_confirmation => return Err(Widens("skip_confirmation")),
        Some(skip) => skip,
        None => false,
    };
    if let Some(connections) = &narrowing.connections {
        policy.connections = kept_of(&parent.connections, connections, "connections")?;
    }
    // Step 3 of the built-in tools: the host contract's one rule.
    let access = parent.access().narrow(narrowing.tools.as_ref(), narrowing.mcp_servers.as_deref()).map_err(|ai_harness::tool_policy::Widens(field)| Widens(field))?;
    policy.tools = access.tools;
    policy.mcp_servers = access.mcp_servers;
    if let Some(bytes) = narrowing.files_bytes {
        // An end user's room on the token (`files::Holder::of`); the short token's is no more.
        let one = parent.files_bytes_per_user.unwrap_or(parent.files_bytes).min(parent.files_bytes);
        if bytes > one {
            return Err(Widens("files_bytes"));
        }
        policy.files_bytes_per_user = Some(bytes);
    }
    if let Some(seconds) = narrowing.files_ttl_seconds {
        if seconds > parent.files_ttl_seconds {
            return Err(Widens("files_ttl_seconds"));
        }
        policy.files_ttl_seconds = seconds;
    }
    if let Some(origins) = &narrowing.cors_origins {
        policy.cors_origins = kept_of(&parent.cors_origins, origins, "cors_origins")?;
    }
    if let Some(turns) = narrowing.concurrency_per_user {
        if turns > parent.user_concurrency() {
            return Err(Widens("concurrency_per_user"));
        }
        policy.concurrency_per_user = Some(turns);
    }
    Ok(policy)
}

/// What a short token is signed for. Every field is there, and no other: one
/// that does not read so was not made by this server.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims {
    /// The short token's own id (its row's).
    i: String,
    /// The token it stands on.
    t: String,
    /// The end user it is for.
    u: String,
    /// When it ends, in seconds since the epoch.
    e: i64,
    /// The generation of the key it was signed under.
    g: u64,
    n: Narrowing,
}

/// The key short tokens are signed with: derived from the secret, never the
/// secret itself. Its `Debug` says nothing.
struct SigningKey([u8; KEY_BYTES]);

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SigningKey(..)")
    }
}

type Mac256 = Hmac<Sha256>;

/// HKDF-SHA256 (RFC 5869) of one block: what `ikm` gives for `info` under `salt`.
fn hkdf(salt: &[u8], ikm: &[u8], info: &[u8]) -> [u8; KEY_BYTES] {
    let mut extract = <Mac256 as Mac>::new_from_slice(salt).expect("HMAC takes a key of any length");
    extract.update(ikm);
    let prk = extract.finalize().into_bytes();
    let mut expand = <Mac256 as Mac>::new_from_slice(&prk).expect("HMAC takes a key of any length");
    expand.update(info);
    expand.update(&[1]);
    expand.finalize().into_bytes().into()
}

impl SigningKey {
    fn of_secret(secret: &[u8]) -> Self {
        Self(hkdf(KEY_SALT, secret, KEY_USE))
    }

    fn mac(&self) -> Mac256 {
        <Mac256 as Mac>::new_from_slice(&self.0).expect("HMAC takes a key of any length")
    }

    /// The tag of what is signed (`aics_1.<claims>`).
    fn tag(&self, signed: &str) -> String {
        let mut mac = self.mac();
        mac.update(signed.as_bytes());
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    /// Whether `tag` is the tag of `signed`, compared in constant time.
    fn signs(&self, signed: &str, tag: &[u8]) -> bool {
        let mut mac = self.mac();
        mac.update(signed.as_bytes());
        mac.verify_slice(tag).is_ok()
    }
}

/// The generation of the signing key and the key, as `conn` holds them; made
/// when there is none and `make` says so (the first of two processes that make
/// it at once wins: both read the one that is kept).
fn signing_key(conn: &Connection, make: bool) -> Result<Option<(u64, SigningKey)>> {
    let read = |conn: &Connection| conn.query_row("SELECT generation, value FROM secrets WHERE name = ?1", [KEY_SECRET], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))).optional();
    let found = match read(conn)? {
        Some(found) => Some(found),
        None if make => {
            use rand::RngCore;
            let mut secret = [0u8; KEY_BYTES];
            rand::rngs::OsRng.fill_bytes(&mut secret);
            conn.execute("INSERT OR IGNORE INTO secrets (name, generation, value) VALUES (?1, 1, ?2)", params![KEY_SECRET, secret.to_vec()])?;
            read(conn)?
        }
        None => None,
    };
    Ok(found.and_then(|(generation, secret)| (secret.len() == KEY_BYTES && generation > 0).then(|| (generation as u64, SigningKey::of_secret(&secret)))))
}

/// A new signing key and the next generation, in one transaction, and the rows
/// of every short token made before taken out with them: each is refused from
/// the next request, whatever its end (RS-9). Returns the new generation.
pub fn rotate_key(db: &Db) -> Result<u64> {
    use rand::RngCore;
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current: i64 = tx.query_row("SELECT generation FROM secrets WHERE name = ?1", [KEY_SECRET], |row| row.get(0)).optional()?.unwrap_or(0);
        let next = current.max(0) + 1;
        let mut secret = [0u8; KEY_BYTES];
        rand::rngs::OsRng.fill_bytes(&mut secret);
        tx.execute(
            "INSERT INTO secrets (name, generation, value) VALUES (?1, ?2, ?3) ON CONFLICT(name) DO UPDATE SET generation = excluded.generation, value = excluded.value",
            params![KEY_SECRET, next, secret.to_vec()],
        )?;
        tx.execute("DELETE FROM session_tokens", [])?;
        tx.commit()?;
        Ok(next as u64)
    })
}

/// `aics_1.<claims>`: what is signed.
fn signed_part(payload: &str) -> String {
    format!("{PREFIX}{VERSION}.{payload}")
}

/// A short token of `claims`, signed with `key`.
fn sign(key: &SigningKey, claims: &Claims) -> String {
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("claims are JSON"));
    let signed = signed_part(&payload);
    let tag = key.tag(&signed);
    format!("{signed}.{tag}")
}

/// What `presented` says, if it is a short token this server signed with the
/// key it has now: its form, its tag and its claims, nothing of the database
/// but the key. `None` for anything else.
fn read_claims(conn: &Connection, presented: &str) -> Result<Option<Claims>> {
    if presented.len() > MAX_CHARS {
        return Ok(None);
    }
    let Some((signed, tag)) = presented.rsplit_once('.') else { return Ok(None) };
    let Some(payload) = signed.strip_prefix(PREFIX).and_then(|rest| rest.strip_prefix(VERSION)).and_then(|rest| rest.strip_prefix('.')) else { return Ok(None) };
    if payload.is_empty() || !payload.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
        return Ok(None);
    }
    // A tag has one spelling: base64's strict decoding refuses the others.
    let Some(tag) = URL_SAFE_NO_PAD.decode(tag).ok().filter(|tag| tag.len() == KEY_BYTES) else { return Ok(None) };
    let Some((generation, key)) = signing_key(conn, false)? else { return Ok(None) };
    if !key.signs(signed, &tag) {
        return Ok(None);
    }
    let Some(claims) = URL_SAFE_NO_PAD.decode(payload).ok().and_then(|bytes| serde_json::from_slice::<Claims>(&bytes).ok()) else { return Ok(None) };
    // Signed under a key that has been replaced: made before the key was rotated.
    if claims.g != generation {
        return Ok(None);
    }
    Ok(Some(claims))
}

/// The token a short token stands for, as the server treats it: the token it
/// stands on, narrowed now, with its end user (`TokenRecord::short`). `None` for
/// a token that is not one this server signed with its key of now, that ran
/// out, that was revoked (its row is gone), or that stands on a token revoked or
/// narrowed below what it asked for. Called by the token layer alone
/// (`api::authenticate`, `guards.rs`).
pub(crate) fn verify(db: &Db, presented: &str) -> Result<Option<TokenRecord>> {
    db.with(|conn| {
        let Some(claims) = read_claims(conn, presented)? else { return Ok(None) };
        let now = now_ms();
        if claims.e.saturating_mul(1000) <= now {
            return Ok(None);
        }
        let row = conn
            .query_row("SELECT token, end_user, expires_at FROM session_tokens WHERE id = ?1", [&claims.i], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?)))
            .optional()?;
        if row != Some((claims.t.clone(), claims.u.clone(), claims.e.saturating_mul(1000))) {
            return Ok(None);
        }
        let Some(parent) = tokens::live_by_id(conn, &claims.t)? else { return Ok(None) };
        // Narrowed again now, by the token as it is now: one that asked for more
        // than the token has since come to have is refused.
        let Ok(policy) = narrow(&parent.policy, &claims.n) else { return Ok(None) };
        Ok(Some(TokenRecord { policy, short: Some(ShortToken { id: claims.i, end_user: claims.u, expires_at: claims.e }), ..parent }))
    })
}

/// Whether the short token `short` of the token `token_id` still holds for a turn
/// it began: its token is live, and it was not revoked (its row is there). One
/// that ran out in the middle of the turn holds until it is revoked (it was good
/// when the turn began): its row is kept for `KEPT_AFTER_END_MS` after its end.
/// What a running turn looks at before every step or tool.
pub fn still_holds(db: &Db, token_id: &str, short: &ShortToken) -> bool {
    tokens::is_live(db, token_id) && db.with(|conn| Ok(conn.query_row("SELECT 1 FROM session_tokens WHERE id = ?1 AND token = ?2", params![short.id, token_id], |_| Ok(())).optional()?.is_some())).unwrap_or(false)
}

/// Why a short token was not made.
#[derive(Debug, PartialEq, Eq)]
enum NotMade {
    /// The token was revoked meanwhile.
    Revoked,
    /// The end user has as many as the token's policy says.
    TooMany,
    /// The claims make a token longer than one may be.
    TooLong,
}

/// A short token made: the token, its id and its end.
struct Made {
    token: String,
    id: String,
    expires_at: i64,
}

/// Make a short token of the token `token_id` for `end_user`, that ends at
/// `expires_at` (seconds), narrowed by `narrowing`: in one transaction, the end
/// user's short tokens that have not ended are counted against `most` (the rows
/// of the ones that ended stay for their turns, `KEPT_AFTER_END_MS`), and its row
/// written. The key is made if there is none.
fn issue(db: &Db, token_id: &str, end_user: &str, expires_at: i64, narrowing: Narrowing, most: u32, now: i64) -> Result<std::result::Result<Made, NotMade>> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if tokens::live_by_id(&tx, token_id)?.is_none() {
            return Ok(Err(NotMade::Revoked));
        }
        let held: i64 = tx.query_row("SELECT COUNT(*) FROM session_tokens WHERE token = ?1 AND end_user = ?2 AND expires_at > ?3", params![token_id, end_user, now], |row| row.get(0))?;
        if held >= i64::from(most) {
            return Ok(Err(NotMade::TooMany));
        }
        let (generation, key) = signing_key(&tx, true)?.ok_or_else(|| crate::error::Error::Invalid("the signing key of the short tokens is not one".to_string()))?;
        let id = crate::util::random_hex(16);
        let token = sign(&key, &Claims { i: id.clone(), t: token_id.to_string(), u: end_user.to_string(), e: expires_at, g: generation, n: narrowing });
        if token.len() > MAX_CHARS {
            return Ok(Err(NotMade::TooLong));
        }
        tx.execute(
            "INSERT INTO session_tokens (id, token, end_user, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, token_id, end_user, now, expires_at.saturating_mul(1000)],
        )?;
        tx.commit()?;
        Ok(Ok(Made { token, id, expires_at }))
    })
}

/// The rows of the short tokens that ended `KEPT_AFTER_END_MS` ago or longer go
/// (the tokens were refused from their end; a turn one of them began ends with
/// its row). How many went.
pub fn sweep(db: &Db, now: i64) -> Result<usize> {
    db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE expires_at <= ?1", [now.saturating_sub(KEPT_AFTER_END_MS)])?))
}

/// The body of `POST /v1/session-tokens`.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields, rename = "SessionTokenRequest"))]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The end user it is for: the app's name of the user, in the one form every
    /// place keeps it in (`tokens::end_user_name`).
    pub end_user: String,
    /// How long it lasts: 1 to 86,400 seconds (one hour when not said).
    #[serde(default)]
    pub ttl_seconds: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Narrowing>"))]
    pub narrow: Narrowing,
}

/// What `POST /v1/session-tokens` answers. Its `Debug` leaves the token out.
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionTokenResponse"))]
pub struct Response {
    /// The short token (`aics_…`), to give to the user's screen.
    pub token: String,
    /// Its id, to revoke it by (`DELETE /v1/session-tokens/{id}`).
    pub id: String,
    pub end_user: String,
    /// When it ends, in seconds since the epoch.
    pub expires_at: i64,
    pub ttl_seconds: u64,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response").field("id", &self.id).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// What `DELETE /v1/session-tokens/{id}` and `DELETE /v1/session-tokens?end_user=`
/// answer: how many were revoked.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionTokensRevoked"))]
pub struct Revoked {
    pub revoked: u64,
}

fn refused(status: StatusCode, code: &'static str) -> ApiError {
    ApiError::new(status, code)
}

/// The token of a request that may make or revoke short tokens: one an admin
/// made. A short token cannot make another (it would outlast or outnumber what
/// it was given) nor revoke one.
fn maker(principal: Principal) -> std::result::Result<TokenRecord, ApiError> {
    match principal.0.short {
        Some(_) => Err(refused(StatusCode::FORBIDDEN, "session_token_not_allowed")),
        None => Ok(principal.0),
    }
}

fn internal(error: crate::error::Error) -> ApiError {
    tracing::error!(%error, "the short tokens could not be read or written");
    refused(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

/// `POST /v1/session-tokens`: a short token for one end user of the app that
/// holds this token.
pub async fn create(State(state): State<AppState>, Extension(principal): Extension<Principal>, body: axum::body::Bytes) -> std::result::Result<Json<Response>, ApiError> {
    let token = maker(principal)?;
    let request: Request = serde_json::from_slice(&body).map_err(|_| refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"))?;
    let end_user = tokens::end_user_name(&request.end_user).ok_or_else(|| refused(StatusCode::BAD_REQUEST, "invalid_end_user"))?;
    let ttl = request.ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS);
    if ttl == 0 || ttl > MAX_TTL_SECONDS {
        return Err(refused(StatusCode::BAD_REQUEST, "invalid_ttl"));
    }
    if !request.narrow.problems().is_empty() {
        return Err(refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"));
    }
    // Held to the token now, so a request for more is refused at once.
    narrow(&token.policy, &request.narrow).map_err(|_| refused(StatusCode::BAD_REQUEST, "narrowing_widens"))?;
    // How often: within the token's minute of its own (a flood of end users' names is not let fill the table).
    state.limits.admit_short_token(&token.id, token.policy.rate_per_minute).map_err(|refusal| refused(StatusCode::TOO_MANY_REQUESTS, refusal.code).retry_after(refusal.retry_after_seconds))?;
    let now = now_ms();
    let expires_at = now / 1000 + ttl as i64;
    let (token_id, user, most, narrowing) = (token.id.clone(), end_user.clone(), token.policy.session_tokens_per_user, request.narrow);
    let made = state.db.run(move |db| issue(db, &token_id, &user, expires_at, narrowing, most, now)).await.map_err(internal)?;
    match made {
        Ok(made) => Ok(Json(Response { token: made.token, id: made.id, end_user, expires_at: made.expires_at, ttl_seconds: ttl })),
        Err(NotMade::Revoked) => Err(refused(StatusCode::UNAUTHORIZED, "invalid_token")),
        // One user cannot ask for short tokens without end: the count of those that have not ended is the token's to set.
        Err(NotMade::TooMany) => Err(refused(StatusCode::TOO_MANY_REQUESTS, "too_many_session_tokens").retry_after(30)),
        Err(NotMade::TooLong) => Err(refused(StatusCode::BAD_REQUEST, "invalid_session_token_request")),
    }
}

/// `DELETE /v1/session-tokens/{id}`: the short token `id` of this token's is
/// refused from its next request (a turn it runs ends before its next step). One
/// that is another token's, or never was, is the same `404 session_token_not_found`.
pub async fn revoke(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> std::result::Result<Json<Revoked>, ApiError> {
    let token = maker(principal)?;
    let gone = state.db.run(move |db| db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE id = ?1 AND token = ?2", params![id, token.id])?))).await.map_err(internal)?;
    if gone == 0 {
        return Err(refused(StatusCode::NOT_FOUND, "session_token_not_found"));
    }
    Ok(Json(Revoked { revoked: gone as u64 }))
}

/// The end user `?end_user=<name>` names, and nothing else: the name read as a
/// header's is (`tokens::end_user_encoded`: percent-encoded, a `+` is a `+`), so
/// the user a header named is the user a query revokes.
fn named_in(query: Option<&str>) -> std::result::Result<String, ApiError> {
    let mut named = None;
    for pair in query.unwrap_or_default().split('&').filter(|pair| !pair.is_empty()) {
        let Some(("end_user", value)) = pair.split_once('=') else {
            return Err(refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"));
        };
        if named.is_some() {
            return Err(refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"));
        }
        named = Some(value);
    }
    named.and_then(tokens::end_user_encoded).ok_or_else(|| refused(StatusCode::BAD_REQUEST, "invalid_end_user"))
}

/// `DELETE /v1/session-tokens?end_user=<name>`: every short token of this
/// token's for the end user is refused from its next request (a user who logged
/// out, or was shut out). How many there were; none is not an error.
pub async fn revoke_users(State(state): State<AppState>, Extension(principal): Extension<Principal>, RawQuery(query): RawQuery) -> std::result::Result<Json<Revoked>, ApiError> {
    let token = maker(principal)?;
    let end_user = named_in(query.as_deref())?;
    let gone = state.db.run(move |db| db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE token = ?1 AND end_user = ?2", params![token.id, end_user])?))).await.map_err(internal)?;
    Ok(Json(Revoked { revoked: gone as u64 }))
}

#[cfg(test)]
mod tests;
