//! Short tokens (ai-router-2026-11-01.md section 5): a token for one user of an
//! app, that lasts a while, and that can do less than the token that made it.
//!
//! The app's server asks for one (`POST /v1/session-tokens`) and hands it to the
//! app's screen, so the screen can talk to the router itself without the app's
//! own token leaving the server. The token is the claims (whose, for whom, until
//! when, how much narrower) signed with a key the router keeps in its database
//! and nowhere else: nothing about it is stored, and it is checked each time
//! against the token it stands on (a revoked token takes its short ones with it,
//! and a short token is never wider than the token is now).

use crate::api::{ApiError, AppState, Principal};
use crate::db::Db;
use crate::error::Result;
use crate::policy::{Concurrency, Policy, ServiceKind};
use crate::tokens::{self, TokenRecord};
use crate::util::now_ms;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use ai_router_core::arbiter::gpu::LeaseClass;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

/// What a short token starts with, apart from an admin's `air_`.
pub const PREFIX: &str = "airs_";
/// The longest a short token may be: its claims are in it.
pub const MAX_CHARS: usize = 4096;
/// The longest a short token may last, and how long it does when it is not told.
pub const MAX_TTL_SECONDS: u64 = 24 * 60 * 60;
pub const DEFAULT_TTL_SECONDS: u64 = 60 * 60;
/// The longest name of an end user (the turn API's).
const MAX_END_USER_CHARS: usize = super::turns::request::MAX_END_USER_CHARS;

/// How a short token is narrower than the token it stands on. What it does not
/// say is the token's own. Every entry has to be inside what the token has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct Narrowing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "Array<string>"))]
    pub services: Option<Vec<ServiceKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_providers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_class: Option<LeaseClass>,
    /// How many calls of each class at once, for the classes it names (the
    /// token's own for the others).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "{ interactive?: number, user_job?: number, batch?: number }"))]
    pub concurrency: Option<Concurrency>,
    /// The built-in providers it keeps (`builtin:web`); the others go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_ttl_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_per_minute: Option<u32>,
    /// The origins a page may call from with this token: some of the token's own, which a short token has all of
    /// otherwise (`[]` for none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cors_origins: Option<Vec<String>>,
    /// Whether the short token's holder may skip confirmation (`full`,
    /// `always_allow`): the token's own unless `false` is said here (a short token
    /// for a screen the app does not trust with it). `true` is never more than the
    /// token has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_confirmation: Option<bool>,
}

/// `parent` made narrower by `narrowing`: `Err(field)` for the first field that
/// asks for more than the token has.
pub fn narrow(parent: &Policy, narrowing: &Narrowing) -> std::result::Result<Policy, &'static str> {
    let mut policy = parent.clone();
    // A short token never reads the router's own state.
    policy.admin = false;
    // The token's own, which `false` narrows (the RAG-System's chat runs its users'
    // turns under short tokens of the token that may skip confirmation: they skip too).
    if let Some(skip) = narrowing.skip_confirmation {
        if skip && !parent.skip_confirmation {
            return Err("skip_confirmation");
        }
        policy.skip_confirmation = skip;
    }
    if let Some(models) = &narrowing.models {
        if models.iter().any(|name| !parent.lists(name)) {
            return Err("models");
        }
        policy.models = models.clone();
    }
    if let Some(services) = &narrowing.services {
        if services.iter().any(|service| !parent.allows_service(*service)) {
            return Err("services");
        }
        policy.services = services.clone();
    }
    if let Some(external) = narrowing.external_providers {
        if external && !parent.external_providers {
            return Err("external_providers");
        }
        policy.external_providers = external;
    }
    if let Some(class) = narrowing.max_class {
        // `Interactive` is the most urgent and sorts first.
        if class < parent.max_class {
            return Err("max_class");
        }
        policy.max_class = class;
        policy.default_class = parent.default_class.max(class);
    }
    if let Some(concurrency) = narrowing.concurrency {
        policy.concurrency = Concurrency {
            interactive: concurrency.interactive.min(parent.concurrency.interactive),
            user_job: concurrency.user_job.min(parent.concurrency.user_job),
            batch: concurrency.batch.min(parent.concurrency.batch),
        };
    }
    if let Some(kept) = &narrowing.tools {
        if kept.iter().any(|entry| !entry.starts_with("builtin:") || !parent.tools.provider_allowed(entry)) {
            return Err("tools");
        }
        for key in parent.tools.builtin_providers().into_keys() {
            let on = kept.contains(&key);
            policy.tools.providers.insert(key, on);
        }
    }
    if let Some(servers) = &narrowing.mcp_servers {
        if servers.iter().any(|server| !parent.mcp_servers.contains(server)) {
            return Err("mcp_servers");
        }
        policy.mcp_servers = servers.clone();
    }
    if let Some(bytes) = narrowing.files_bytes {
        if bytes > parent.files_bytes {
            return Err("files_bytes");
        }
        policy.files_bytes = bytes;
    }
    if let Some(ttl) = narrowing.files_ttl_seconds {
        if ttl > parent.files_ttl_seconds {
            return Err("files_ttl_seconds");
        }
        policy.files_ttl_seconds = ttl;
    }
    if let Some(origins) = &narrowing.cors_origins {
        if origins.iter().any(|origin| !parent.cors_origins.contains(origin)) {
            return Err("cors_origins");
        }
        policy.cors_origins = origins.clone();
    }
    if let Some(rate) = narrowing.rate_per_minute {
        if rate > parent.rate_per_minute || rate == 0 {
            return Err("rate_per_minute");
        }
        policy.rate_per_minute = rate;
    }
    Ok(policy)
}

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    /// The token it stands on.
    t: String,
    /// The user it is for.
    u: String,
    /// When it ends (seconds).
    e: i64,
    #[serde(default)]
    n: Narrowing,
    /// The generation of the key it was signed under (`Db::rotate_session_key`).
    #[serde(default)]
    g: u64,
}

type Mac256 = Hmac<Sha256>;

fn sign(key: &[u8], payload: &str) -> String {
    let mut mac = <Mac256 as Mac>::new_from_slice(key).expect("a key of any length");
    mac.update(payload.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// A short token of the claims, signed.
fn issue(key: &[u8], claims: &Claims) -> String {
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("claims are json"));
    format!("{PREFIX}{payload}.{}", sign(key, &payload))
}

/// The token a short token stands for, as the router treats it: the token it
/// stands on, narrowed, with its end user. `None` for a token that is not
/// signed with the router's key, is out of time, or stands on a token that is
/// gone or revoked.
pub fn verify(db: &Db, presented: &str) -> Result<Option<TokenRecord>> {
    let Some(rest) = presented.strip_prefix(PREFIX).filter(|_| presented.len() <= MAX_CHARS) else { return Ok(None) };
    let Some((payload, signature)) = rest.split_once('.') else { return Ok(None) };
    let (generation, key) = db.session_signing()?;
    let expected = sign(&key, payload);
    if !bool::from(expected.as_bytes().ct_eq(signature.as_bytes())) {
        return Ok(None);
    }
    let Some(claims) = URL_SAFE_NO_PAD.decode(payload).ok().and_then(|bytes| serde_json::from_slice::<Claims>(&bytes).ok()) else { return Ok(None) };
    // Signed under a key that has been replaced: made before the key was rotated.
    if claims.e <= now_ms() / 1000 || claims.g != generation {
        return Ok(None);
    }
    let Some(parent) = tokens::live_by_id(db, &claims.t)? else { return Ok(None) };
    // Narrowed again now, by the token as it is now: one that asked for more
    // than the token has since come to have is refused.
    let Ok(policy) = narrow(&parent.policy, &claims.n) else { return Ok(None) };
    Ok(Some(TokenRecord { policy, end_user: Some(claims.u), ..parent }))
}

/// The body of `POST /v1/session-tokens`.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields, rename = "SessionTokenRequest"))]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub end_user: String,
    #[serde(default)]
    pub ttl_seconds: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Narrowing>"))]
    pub narrow: Narrowing,
}

/// What `POST /v1/session-tokens` answers.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SessionTokenResponse"))]
pub struct Response {
    /// The short token (`airs_…`), to give to the user's screen.
    pub token: String,
    pub end_user: String,
    /// When it ends, in seconds since the epoch.
    pub expires_at: i64,
    pub ttl_seconds: u64,
}

fn refused(status: StatusCode, code: &'static str) -> ApiError {
    ApiError::new(status, code)
}

/// `POST /v1/session-tokens`: a short token for one user of the app that holds
/// this token. A short token cannot make another.
pub async fn create(State(state): State<AppState>, Extension(principal): Extension<Principal>, body: axum::body::Bytes) -> std::result::Result<Json<Response>, ApiError> {
    let token = principal.0;
    if token.end_user.is_some() {
        return Err(refused(StatusCode::FORBIDDEN, "session_token_not_allowed"));
    }
    let request: Request = serde_json::from_slice(&body).map_err(|_| refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"))?;
    let end_user = request.end_user.trim().to_string();
    if end_user.is_empty() || end_user.chars().count() > MAX_END_USER_CHARS || end_user.chars().any(|c| c.is_control() || c == '/') {
        return Err(refused(StatusCode::BAD_REQUEST, "invalid_end_user"));
    }
    let ttl = request.ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS);
    if ttl == 0 || ttl > MAX_TTL_SECONDS {
        return Err(refused(StatusCode::BAD_REQUEST, "invalid_ttl"));
    }
    // Held to the token now, so a request for more is refused at once.
    narrow(&token.policy, &request.narrow).map_err(|_| refused(StatusCode::BAD_REQUEST, "narrowing_widens"))?;
    let (generation, key) = state.db.session_signing().map_err(|error| {
        tracing::error!(%error, "the signing key could not be read");
        refused(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })?;
    let expires = now_ms() / 1000 + ttl as i64;
    // One user cannot ask for short tokens without end: the count of those that have not ended is the token's to set.
    if !state.serving.limits.issue_short_token(&token.id, &end_user, token.policy.session_tokens_per_user, now_ms() / 1000, expires) {
        return Err(refused(StatusCode::TOO_MANY_REQUESTS, "too_many_session_tokens").retry_after(30));
    }
    let short = issue(&key, &Claims { t: token.id.clone(), u: end_user.clone(), e: expires, n: request.narrow, g: generation });
    if short.len() > MAX_CHARS {
        return Err(refused(StatusCode::BAD_REQUEST, "invalid_session_token_request"));
    }
    Ok(Json(Response { token: short, end_user, expires_at: expires, ttl_seconds: ttl }))
}

#[cfg(test)]
mod tests;
