//! The chat's tokens: made here, kept as a hash, found by a constant-time
//! comparison, each with its policy and the AI-Router token its turns call
//! AI-Router with (chat-product-split-2026-11-07.md sections 2 and 3).
//!
//! The shape is AI-Router's (its `tokens.rs`), the fields the chat's: a chat
//! token is not an AI-Router token, and the bound AI-Router token is the
//! operator's choice of what AI-Router lets this app's turns use.

use crate::db::Db;
use crate::error::{Error, Result};
use crate::policy::Policy;
use crate::util::now_ms;
use base64::Engine;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// What a token starts with, so one found in a log or a repository is known
/// for what it is (AI-Router's are `air_`).
pub const TOKEN_PREFIX: &str = "aic_";
/// Bytes of randomness in a token (256 bits).
const SECRET_BYTES: usize = 32;
/// The longest token the server reads from a header; a longer one is not one.
pub const MAX_TOKEN_CHARS: usize = 256;
/// The longest name an admin gives a token.
const MAX_NAME_CHARS: usize = 64;
/// The longest AI-Router token an admin binds.
const MAX_ROUTER_TOKEN_CHARS: usize = 1024;

/// The longest name of an end user, in characters, wherever it is given: room
/// for an app's opaque id. The same as AI-Router's (`X-AI-End-User`), which the
/// chat server names its end users to (C2).
pub const MAX_END_USER_CHARS: usize = 256;

/// An end user's name as a caller gives it (a turn's `end_user`), made the one
/// form every place keeps: trimmed, 1 to [`MAX_END_USER_CHARS`] characters, no
/// control character. `None`: not a name.
///
/// A `/` is taken. A name is joined to its token's id with a `/` into a key
/// ([`holder_of`]), and the id is hex with no `/` in it, so the first `/`
/// always ends the id: `token/a/b` is only ever the user `a/b` of `token`. The
/// key is compared whole and never split, nor made a path.
pub fn end_user_name(text: &str) -> Option<String> {
    let name = text.trim();
    (!name.is_empty() && name.chars().count() <= MAX_END_USER_CHARS && !name.chars().any(char::is_control)).then(|| name.to_string())
}

/// An end user's name as a header (`X-AI-End-User`) or a query (`?end_user=`)
/// carries it: UTF-8, percent-encoded (`encodeURIComponent`), so a name of any
/// script fits. `%XX` is the byte and the rest is itself (a `+` is a `+`, never a
/// space), then the one form of a name ([`end_user_name`]). `None`: a `%` not
/// followed by two hex digits, bytes that are not UTF-8, or not a name. The one
/// reader of an encoded name, so a name revoked by a query is the name a header
/// gave.
pub fn end_user_encoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let digits = bytes.get(at + 1..at + 3).filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))?;
            out.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    end_user_name(&String::from_utf8(out).ok()?)
}

/// The holder of `end_user` of the token `token_id` (none: the token's own):
/// whose a turn and its cards are.
pub fn holder_of(token_id: &str, end_user: Option<&str>) -> String {
    match end_user {
        Some(end_user) => format!("{token_id}/{end_user}"),
        None => token_id.to_string(),
    }
}

/// The holder a token is when the request names no end user: who may follow,
/// stop and answer its turns. A short token is its end user's
/// (`TokenRecord::own_end_user`): a page holding one does not reach the turns of
/// another user, nor the app's.
pub fn owner_of(token: &TokenRecord) -> String {
    holder_of(&token.id, token.own_end_user())
}

/// A request of a short token that names an end user who is not the token's
/// (`TokenRecord::end_user_for`): refused, never read as the token's own user
/// (`403 end_user_mismatch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotItsUser;

/// The AI-Router token bound to a chat token: sent to AI-Router as it is, and
/// never shown. Its `Debug` says nothing, so it does not reach a log by being
/// printed with `{:?}` (a `TokenRecord` is printed whole in a failed test).
#[derive(Clone, PartialEq, Eq)]
pub struct RouterToken(String);

impl RouterToken {
    /// A token as the admin gave it, with its line's end trimmed: what may go in
    /// a header (printable ASCII, no space), up to a length no token reaches.
    pub fn parse(text: &str) -> Result<Self> {
        let token = text.trim();
        let fits = !token.is_empty() && token.len() <= MAX_ROUTER_TOKEN_CHARS && token.bytes().all(|byte| byte.is_ascii_graphic());
        if !fits {
            return Err(Error::Invalid(format!("an AI-Router token is 1 to {MAX_ROUTER_TOKEN_CHARS} printable ASCII characters, without spaces")));
        }
        Ok(Self(token.to_string()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for RouterToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RouterToken(..)")
    }
}

/// A token as the database holds it: no secret of its own in it. A short token
/// (`session_tokens`) is the token it stands on, its policy narrowed, with what
/// it was signed for (`short`).
#[derive(Debug, Clone, PartialEq)]
pub struct TokenRecord {
    pub id: String,
    pub name: String,
    pub policy: Policy,
    /// The AI-Router token the token's turns call AI-Router with; none: not
    /// bound, and its turns are refused (`router_token_missing`).
    pub router_token: Option<RouterToken>,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
    /// A short token's own: none for a token an admin made.
    pub short: Option<ShortToken>,
}

/// What a short token was signed for, besides its narrowing (which is in its
/// policy): its own id, the end user it is for, when it ends. Not the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortToken {
    pub id: String,
    pub end_user: String,
    /// Seconds since the epoch.
    pub expires_at: i64,
}

impl TokenRecord {
    /// The end user a short token is for (signed in it); none for a token an
    /// admin made.
    pub fn own_end_user(&self) -> Option<&str> {
        self.short.as_ref().map(|short| short.end_user.as_str())
    }

    /// Who within the token a request is for: the one place that decides it
    /// (whose a turn, its cards and the files are, who AI-Router is told the turn
    /// is for). A token an admin made acts for the end user the request names
    /// (`end_user`, `X-AI-End-User`), or for itself. A short token acts for its own
    /// end user only: a request that names no one is the token's user's, one that
    /// names the same user is too, and one that names another is refused
    /// ([`NotItsUser`]), so a page holding a user's token cannot act as another
    /// user, and an app that names a user by mistake is told.
    pub fn end_user_for<'a>(&'a self, named: Option<&'a str>) -> std::result::Result<Option<&'a str>, NotItsUser> {
        match (self.own_end_user(), named) {
            (Some(own), Some(named)) if own != named => Err(NotItsUser),
            (Some(own), _) => Ok(Some(own)),
            (None, named) => Ok(named),
        }
    }
}

/// A new token's secret, shown once. Its `Debug` says nothing.
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// `aic_` and 32 random bytes in URL-safe base64.
fn generate() -> Secret {
    let mut bytes = [0u8; SECRET_BYTES];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    Secret(format!("{TOKEN_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

/// The SHA-256 of a token, in hex: all the database keeps of it.
fn hash_of(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn record_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<(TokenRecord, String)> {
    let policy: String = row.get(3)?;
    let policy = serde_json::from_str::<Policy>(&policy).map_err(|error| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(error)))?;
    let router_token: Option<String> = row.get(4)?;
    Ok((
        TokenRecord { id: row.get(0)?, name: row.get(1)?, policy, router_token: router_token.map(RouterToken), created_at: row.get(5)?, revoked_at: row.get(6)?, short: None },
        row.get(2)?,
    ))
}

const COLUMNS: &str = "id, name, hash, policy, router_token, created_at, revoked_at";

/// Make a token for `name` with `policy`, bound to `router_token` when one is
/// given; the secret is returned once, and only its hash is kept.
pub fn create(db: &Db, name: &str, policy: Policy, router_token: Option<RouterToken>) -> Result<(TokenRecord, Secret)> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!("a token's name is 1 to {MAX_NAME_CHARS} characters, without control characters")));
    }
    if is_id(name) {
        return Err(Error::Invalid(format!("a token's name is not {ID_HEX_DIGITS} hex digits: that is how a token's id is written, which the commands take in its place")));
    }
    policy.validate()?;
    let secret = generate();
    let mut record = TokenRecord { id: crate::util::random_hex(ID_HEX_DIGITS / 2), name: name.to_string(), policy, router_token, created_at: now_ms(), revoked_at: None, short: None };
    let policy_json = serde_json::to_string(&record.policy).expect("a policy is JSON");
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let taken: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM tokens WHERE name = ?1 AND revoked_at IS NULL)", [&record.name], |row| row.get(0))?;
        if taken {
            return Err(Error::Invalid(format!("a token named {:?} is in use; revoke it or name this one otherwise", record.name)));
        }
        // Made one after another, tokens are listed in the order they were made
        // even within one millisecond: the time never goes back or stands still.
        let latest: i64 = tx.query_row("SELECT COALESCE(MAX(created_at), 0) FROM tokens", [], |row| row.get(0))?;
        record.created_at = record.created_at.max(latest + 1);
        tx.execute(
            "INSERT INTO tokens (id, name, hash, policy, router_token, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![record.id, record.name, hash_of(secret.expose()), policy_json, record.router_token.as_ref().map(RouterToken::expose), record.created_at],
        )?;
        tx.commit()?;
        Ok(())
    })?;
    Ok((record, secret))
}

/// Every token, oldest first.
pub fn list(db: &Db) -> Result<Vec<TokenRecord>> {
    db.with(|conn| all(conn).map(|rows| rows.into_iter().map(|(record, _)| record).collect()))
}

fn all(conn: &Connection) -> Result<Vec<(TokenRecord, String)>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM tokens ORDER BY created_at, id"))?;
    let rows = stmt.query_map([], record_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// How many hex digits a token's id is.
const ID_HEX_DIGITS: usize = 12;

/// Whether `text` is written as a token's id is: no name is (`create`), so the
/// two are never taken for each other.
fn is_id(text: &str) -> bool {
    text.len() == ID_HEX_DIGITS && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The live token whose id or name is `which` (the CLI's way: the admin types
/// either, and what is written as an id is an id), changed by `change` in one
/// transaction.
fn change_live(db: &Db, which: &str, change: impl FnOnce(&rusqlite::Transaction<'_>, &mut TokenRecord) -> Result<()>) -> Result<TokenRecord> {
    let by = if is_id(which) { "id" } else { "name" };
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let found = tx.query_row(&format!("SELECT {COLUMNS} FROM tokens WHERE revoked_at IS NULL AND {by} = ?1"), [which], record_of).optional()?;
        let Some((mut record, _)) = found else {
            return Err(Error::NotFound(format!("a live token {which:?}")));
        };
        change(&tx, &mut record)?;
        tx.commit()?;
        Ok(record)
    })
}

/// Revoke the live token whose id or name is `which`, and every short token it
/// made with it: a short token stands on a live token, and is refused once it
/// does not (`session_tokens::verify` looks again at each request); their rows go
/// in the same transaction.
pub fn revoke(db: &Db, which: &str) -> Result<TokenRecord> {
    change_live(db, which, |tx, record| {
        let now = now_ms();
        tx.execute("UPDATE tokens SET revoked_at = ?1 WHERE id = ?2", params![now, record.id])?;
        tx.execute("DELETE FROM session_tokens WHERE token = ?1", [&record.id])?;
        record.revoked_at = Some(now);
        Ok(())
    })
}

/// Give the live token `which` another policy. The token and its secret stay;
/// the server reads the policy again on the token's next request.
pub fn set_policy(db: &Db, which: &str, policy: Policy) -> Result<TokenRecord> {
    policy.validate()?;
    let policy_json = serde_json::to_string(&policy).expect("a policy is JSON");
    change_live(db, which, |tx, record| {
        tx.execute("UPDATE tokens SET policy = ?1 WHERE id = ?2", params![policy_json, record.id])?;
        record.policy = policy;
        Ok(())
    })
}

/// Bind the live token `which` to another AI-Router token (the first, or one
/// that replaces it). The chat token and its secret stay; the next turn calls
/// AI-Router with the new one.
pub fn set_router_token(db: &Db, which: &str, router_token: RouterToken) -> Result<TokenRecord> {
    change_live(db, which, |tx, record| {
        tx.execute("UPDATE tokens SET router_token = ?1 WHERE id = ?2", params![router_token.expose(), record.id])?;
        record.router_token = Some(router_token);
        Ok(())
    })
}

/// Whether the token `id` is live: what a running turn looks at before every
/// step, so a token revoked in the middle of a turn ends it.
pub fn is_live(db: &Db, id: &str) -> bool {
    db.with(|conn| Ok(conn.query_row("SELECT revoked_at IS NULL FROM tokens WHERE id = ?1", [id], |row| row.get::<_, bool>(0)).unwrap_or(false))).unwrap_or(false)
}

/// The live token whose id is `id`, read on `conn` (a short token's check, in
/// its transaction): none for one that is revoked or never was.
pub fn live_by_id(conn: &Connection, id: &str) -> Result<Option<TokenRecord>> {
    let found = conn.query_row(&format!("SELECT {COLUMNS} FROM tokens WHERE id = ?1 AND revoked_at IS NULL"), [id], record_of).optional()?;
    Ok(found.map(|(record, _)| record))
}

/// The live token `presented` is, if it is one. The presented token is hashed
/// and compared with every stored hash, none skipped on the way, so how long
/// the answer takes does not say how much of a guess was right. A revoked
/// token is compared like the rest and then refused.
pub fn authenticate(db: &Db, presented: &str) -> Result<Option<TokenRecord>> {
    if presented.len() > MAX_TOKEN_CHARS {
        return Ok(None);
    }
    let digest = hash_of(presented);
    let mut found: Option<TokenRecord> = None;
    for (record, stored) in db.with(|conn| all(conn))? {
        if bool::from(stored.as_bytes().ct_eq(digest.as_bytes())) {
            found = Some(record);
        }
    }
    Ok(found.filter(|record| record.revoked_at.is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy::parse(r#"{"tools": {"providers": {"builtin:agent": true}}}"#).unwrap()
    }

    fn bound() -> Option<RouterToken> {
        Some(RouterToken::parse("air_router-secret\n").unwrap())
    }

    #[test]
    fn a_token_is_aic_and_random_and_only_its_hash_is_kept() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy(), bound()).unwrap();
        let (_, other) = create(&db, "other", policy(), None).unwrap();
        assert!(secret.expose().starts_with("aic_") && secret.expose().len() > 40);
        assert_ne!(secret.expose(), other.expose());
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        let (stored_hash, stored_policy): (String, String) = db.with(|conn| Ok(conn.query_row("SELECT hash, policy FROM tokens WHERE id = ?1", [&record.id], |row| Ok((row.get(0)?, row.get(1)?)))?)).unwrap();
        assert_eq!(stored_hash, hex::encode(Sha256::digest(secret.expose().as_bytes())));
        assert!(!stored_policy.contains(secret.expose()));
        let everything: String = db
            .with(|conn| {
                let mut stmt = conn.prepare("SELECT id || name || hash || policy || COALESCE(router_token, '') FROM tokens")?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows.join(""))
            })
            .unwrap();
        assert!(!everything.contains(secret.expose()), "the secret itself is nowhere in the database");
    }

    /// The AI-Router token is kept as it was given (the server sends it), its
    /// line's end trimmed, and is in no `Debug` of the record.
    #[test]
    fn the_router_token_is_kept_to_be_sent_and_never_shown() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy(), bound()).unwrap();
        let found = authenticate(&db, secret.expose()).unwrap().unwrap();
        assert_eq!(found.router_token.as_ref().map(RouterToken::expose), Some("air_router-secret"));
        assert!(!format!("{found:?}").contains("router-secret") && !format!("{record:?}").contains("router-secret"), "{found:?}");
        for bad in ["", "  \n", "air with space", "air_\u{7f}", &"a".repeat(MAX_ROUTER_TOKEN_CHARS + 1), "トークン"] {
            assert!(RouterToken::parse(bad).is_err(), "{bad:?} was taken");
        }
        // Bound later, or bound again: the chat token and its secret stay.
        let (_, unbound) = create(&db, "later", policy(), None).unwrap();
        assert!(authenticate(&db, unbound.expose()).unwrap().unwrap().router_token.is_none());
        set_router_token(&db, "later", RouterToken::parse("air_other").unwrap()).unwrap();
        assert_eq!(authenticate(&db, unbound.expose()).unwrap().unwrap().router_token.unwrap().expose(), "air_other");
        assert!(matches!(set_router_token(&db, "nobody", RouterToken::parse("x").unwrap()), Err(Error::NotFound(_))));
    }

    #[test]
    fn the_right_token_is_found_a_wrong_one_and_a_revoked_one_are_not() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy(), None).unwrap();
        let (_, other) = create(&db, "other", policy(), None).unwrap();
        let check = |token: &str| authenticate(&db, token).unwrap();
        assert_eq!(check(secret.expose()).unwrap().id, record.id);
        assert_eq!(check(other.expose()).unwrap().name, "other");
        assert!(check("aic_wrong").is_none());
        assert!(check("").is_none());
        assert!(check(&secret.expose().to_uppercase()).is_none());
        assert!(check(&"a".repeat(MAX_TOKEN_CHARS + 1)).is_none());
        assert!(is_live(&db, &record.id));
        let revoked = revoke(&db, "chat").unwrap();
        assert!(revoked.revoked_at.is_some());
        assert!(!is_live(&db, &record.id) && !is_live(&db, "nobody"));
        assert!(check(secret.expose()).is_none(), "a revoked token is refused");
        assert!(check(other.expose()).is_some(), "and the others are not touched");
        assert!(matches!(revoke(&db, "chat"), Err(Error::NotFound(_))), "nothing to revoke twice");
    }

    #[test]
    fn a_name_belongs_to_one_live_token() {
        let db = Db::open_in_memory();
        let (record, _) = create(&db, "chat", policy(), None).unwrap();
        assert!(is_id(&record.id), "{}", record.id);
        assert!(create(&db, "chat", policy(), None).is_err());
        assert!(create(&db, "  ", policy(), None).is_err());
        let error = create(&db, &record.id, policy(), None).unwrap_err().to_string();
        assert!(error.contains("hex digits"), "a name written as an id is refused, so a command never takes one for the other: {error}");
        assert!(create(&db, "0123456789AB", policy(), None).is_ok() && create(&db, "0123456789a", policy(), None).is_ok(), "only an id's own form is refused");
        assert_eq!(set_policy(&db, &record.id, policy()).unwrap().name, "chat", "by its id");
        assert_eq!(set_policy(&db, "chat", policy()).unwrap().id, record.id, "by its name");
        revoke(&db, &record.id).unwrap();
        create(&db, "chat", policy(), None).unwrap();
        let listed: Vec<TokenRecord> = list(&db).unwrap().into_iter().filter(|token| token.name == "chat").collect();
        assert_eq!(listed.len(), 2);
        assert!(listed[0].revoked_at.is_some() && listed[1].revoked_at.is_none(), "oldest first");
    }

    #[test]
    fn a_policy_is_changed_for_a_live_token_and_its_secret_stays() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy(), None).unwrap();
        let mut wider = policy();
        wider.skip_confirmation = true;
        let changed = set_policy(&db, &record.id, wider.clone()).unwrap();
        assert_eq!(changed.policy, wider);
        assert!(authenticate(&db, secret.expose()).unwrap().unwrap().policy.skip_confirmation, "the next request sees it");
        let mut bad = policy();
        bad.rate_per_minute = 0;
        assert!(set_policy(&db, &record.id, bad).is_err());
        assert!(authenticate(&db, secret.expose()).unwrap().unwrap().policy.skip_confirmation, "a policy that is not usable changes nothing");
        revoke(&db, &record.id).unwrap();
        assert!(matches!(set_policy(&db, &record.id, policy()), Err(Error::NotFound(_))), "a revoked token is not given a policy");
    }

    #[test]
    fn a_policy_that_is_not_usable_makes_no_token() {
        let db = Db::open_in_memory();
        let mut bad = policy();
        bad.rate_per_minute = 0;
        assert!(create(&db, "chat", bad, None).is_err());
        assert!(list(&db).unwrap().is_empty());
    }

    #[test]
    fn an_end_users_name_is_one_form() {
        assert_eq!(end_user_name("  team/alice "), Some("team/alice".to_string()));
        assert_eq!(end_user_name(&"あ".repeat(MAX_END_USER_CHARS)).map(|name| name.chars().count()), Some(MAX_END_USER_CHARS));
        for bad in ["", "   ", "a\nb", &"a".repeat(MAX_END_USER_CHARS + 1)] {
            assert!(end_user_name(bad).is_none(), "{bad:?}");
        }
        assert_eq!(holder_of("t1", Some("a/b")), "t1/a/b");
        assert_eq!(holder_of("t1", None), "t1");
    }
}
