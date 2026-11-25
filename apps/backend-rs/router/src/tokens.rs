//! Access tokens: made here, kept as a hash, found by a constant-time
//! comparison (ai-router-2026-11-01.md section 5).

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
/// for what it is.
pub const TOKEN_PREFIX: &str = "air_";
/// Bytes of randomness in a token (256 bits).
const SECRET_BYTES: usize = 32;
/// The longest token the server reads from a header; a longer one is not one.
pub const MAX_TOKEN_CHARS: usize = 256;
/// The longest name an admin gives a token.
const MAX_NAME_CHARS: usize = 64;

/// The longest name of an end user, in characters, wherever it is given: room
/// for an app's opaque id (Anthropic's `metadata.user_id` takes up to 256).
pub const MAX_END_USER_CHARS: usize = 256;

/// An end user's name as a caller gives it, wherever it is given (the compatible
/// API's header and fields), made the one form all of them keep: trimmed, 1 to
/// [`MAX_END_USER_CHARS`] characters, no control character. `None`: not a name.
pub fn end_user_name(text: &str) -> Option<String> {
    let name = text.trim();
    (!name.is_empty() && name.chars().count() <= MAX_END_USER_CHARS && !name.chars().any(char::is_control)).then(|| name.to_string())
}

/// A token as the database holds it: no secret in it.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenRecord {
    pub id: String,
    pub name: String,
    pub policy: Policy,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
    /// Set while the admin has the token off for a time ([`set_disabled`]): it
    /// is refused as a revoked one is, and stays live (its name, its policy).
    pub disabled_at: Option<i64>,
}

/// A new token's secret, shown once. Its `Debug` says nothing, so it does not
/// reach a log by being printed with `{:?}`.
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

/// `air_` and 32 random bytes in URL-safe base64.
fn generate() -> Secret {
    let mut bytes = [0u8; SECRET_BYTES];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    Secret(format!("{TOKEN_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

/// The SHA-256 of a token, in hex: all the database keeps of it.
fn hash_of(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn new_id() -> String {
    let mut bytes = [0u8; 6];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn record_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<(TokenRecord, String)> {
    let policy: String = row.get(3)?;
    let policy = serde_json::from_str::<Policy>(&policy)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(error)))?;
    Ok((
        TokenRecord { id: row.get(0)?, name: row.get(1)?, policy, created_at: row.get(4)?, revoked_at: row.get(5)?, disabled_at: row.get(6)? },
        row.get(2)?,
    ))
}

const COLUMNS: &str = "id, name, hash, policy, created_at, revoked_at, disabled_at";

/// Make a token for `name` with `policy`; the secret is returned once, and
/// only its hash is kept.
pub fn create(db: &Db, name: &str, policy: Policy) -> Result<(TokenRecord, Secret)> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(Error::Invalid(format!("a token's name is 1 to {MAX_NAME_CHARS} characters, without control characters")));
    }
    policy.validate()?;
    let secret = generate();
    let mut record = TokenRecord { id: new_id(), name: name.to_string(), policy, created_at: now_ms(), revoked_at: None, disabled_at: None };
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
            "INSERT INTO tokens (id, name, hash, policy, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![record.id, record.name, hash_of(secret.expose()), policy_json, record.created_at],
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

/// Revoke the live token whose id or name is `which` (the CLI's way: the
/// admin types either).
pub fn revoke(db: &Db, which: &str) -> Result<TokenRecord> {
    revoke_where(db, "(id = ?1 OR name = ?1)", which)
}

/// Revoke the live token whose id is `id`: the admin API names a token by its
/// id alone, so a token named like another's id is not taken for it.
pub fn revoke_id(db: &Db, id: &str) -> Result<TokenRecord> {
    revoke_where(db, "id = ?1", id)
}

fn revoke_where(db: &Db, condition: &str, which: &str) -> Result<TokenRecord> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let found = tx
            .query_row(&format!("SELECT {COLUMNS} FROM tokens WHERE revoked_at IS NULL AND {condition}"), [which], record_of)
            .optional()?;
        let Some((mut record, _)) = found else {
            return Err(Error::NotFound(format!("a live token {which:?}")));
        };
        let now = now_ms();
        tx.execute("UPDATE tokens SET revoked_at = ?1 WHERE id = ?2", params![now, record.id])?;
        tx.commit()?;
        record.revoked_at = Some(now);
        Ok(record)
    })
}

/// Give the live token `id` another policy. The token and its secret stay;
/// the server reads the policy again on the token's next request.
pub fn set_policy(db: &Db, id: &str, policy: Policy) -> Result<TokenRecord> {
    set_policy_where(db, "id = ?1", id, policy)
}

/// [`set_policy`] for the live token whose id or name is `which` (the CLI's
/// way, as `revoke`): the setup keeps the policy of the token it made for the
/// app of the machine as it says, without making the token again.
pub fn set_policy_of(db: &Db, which: &str, policy: Policy) -> Result<TokenRecord> {
    set_policy_where(db, "(id = ?1 OR name = ?1)", which, policy)
}

fn set_policy_where(db: &Db, condition: &str, id: &str, policy: Policy) -> Result<TokenRecord> {
    policy.validate()?;
    let policy_json = serde_json::to_string(&policy).expect("a policy is JSON");
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let found = tx
            .query_row(&format!("SELECT {COLUMNS} FROM tokens WHERE revoked_at IS NULL AND {condition}"), [id], record_of)
            .optional()?;
        let Some((mut record, _)) = found else {
            return Err(Error::NotFound(format!("a live token {id:?}")));
        };
        tx.execute("UPDATE tokens SET policy = ?1 WHERE id = ?2", params![policy_json, record.id])?;
        tx.commit()?;
        record.policy = policy;
        Ok(record)
    })
}

/// Turn the live token whose id is `id` off for a time (`off`), or on again
/// (the admin API's way: by id alone, as `revoke_id`). It keeps its secret, its
/// name and its policy; while it is off it is refused as a revoked one is.
pub fn set_disabled(db: &Db, id: &str, off: bool) -> Result<TokenRecord> {
    set_disabled_where(db, "id = ?1", id, off)
}

/// [`set_disabled`] for the live token whose id or name is `which` (the CLI's way).
pub fn set_disabled_of(db: &Db, which: &str, off: bool) -> Result<TokenRecord> {
    set_disabled_where(db, "(id = ?1 OR name = ?1)", which, off)
}

fn set_disabled_where(db: &Db, condition: &str, which: &str, off: bool) -> Result<TokenRecord> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let found = tx
            .query_row(&format!("SELECT {COLUMNS} FROM tokens WHERE revoked_at IS NULL AND {condition}"), [which], record_of)
            .optional()?;
        let Some((mut record, _)) = found else {
            return Err(Error::NotFound(format!("a live token {which:?}")));
        };
        // Turned off twice, it keeps the time it was first turned off.
        let at = if off { Some(record.disabled_at.unwrap_or_else(now_ms)) } else { None };
        tx.execute("UPDATE tokens SET disabled_at = ?1 WHERE id = ?2", params![at, record.id])?;
        tx.commit()?;
        record.disabled_at = at;
        Ok(record)
    })
}

/// The live token `presented` is, if it is one. The presented token is hashed
/// and compared with every stored hash, none skipped on the way, so how long
/// the answer takes does not say how much of a guess was right. A revoked
/// token, and one turned off, is compared like the rest and then refused.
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
    Ok(found.filter(|record| record.revoked_at.is_none() && record.disabled_at.is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap()
    }

    #[test]
    fn a_token_is_air_and_random_and_only_its_hash_is_kept() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy()).unwrap();
        let (_, other) = create(&db, "other", policy()).unwrap();
        assert!(secret.expose().starts_with("air_") && secret.expose().len() > 40);
        assert_ne!(secret.expose(), other.expose());
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        let (stored_hash, stored_policy): (String, String) =
            db.with(|conn| Ok(conn.query_row("SELECT hash, policy FROM tokens WHERE id = ?1", [&record.id], |row| Ok((row.get(0)?, row.get(1)?)))?)).unwrap();
        assert_eq!(stored_hash, hex::encode(Sha256::digest(secret.expose().as_bytes())));
        assert!(!stored_policy.contains(secret.expose()));
        let everything: String = db
            .with(|conn| {
                let mut stmt = conn.prepare("SELECT id || name || hash || policy FROM tokens")?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows.join(""))
            })
            .unwrap();
        assert!(!everything.contains(secret.expose()), "the secret itself is nowhere in the database");
    }

    #[test]
    fn the_right_token_is_found_a_wrong_one_and_a_revoked_one_are_not() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy()).unwrap();
        let (_, other) = create(&db, "other", policy()).unwrap();
        let check = |token: &str| authenticate(&db, token).unwrap();
        assert_eq!(check(secret.expose()).unwrap().id, record.id);
        assert_eq!(check(other.expose()).unwrap().name, "other");
        assert!(check("air_wrong").is_none());
        assert!(check("").is_none());
        assert!(check(&secret.expose().to_uppercase()).is_none());
        assert!(check(&"a".repeat(MAX_TOKEN_CHARS + 1)).is_none());
        let revoked = revoke(&db, "chat").unwrap();
        assert!(revoked.revoked_at.is_some());
        assert!(check(secret.expose()).is_none(), "a revoked token is refused");
        assert!(check(other.expose()).is_some(), "and the others are not touched");
        assert!(matches!(revoke(&db, "chat"), Err(Error::NotFound(_))), "nothing to revoke twice");
    }

    #[test]
    fn a_name_belongs_to_one_live_token() {
        let db = Db::open_in_memory();
        let (record, _) = create(&db, "chat", policy()).unwrap();
        assert!(create(&db, "chat", policy()).is_err());
        assert!(create(&db, "  ", policy()).is_err());
        revoke(&db, &record.id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        create(&db, "chat", policy()).unwrap();
        let listed = list(&db).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed[0].revoked_at.is_some() && listed[1].revoked_at.is_none());
    }

    #[test]
    fn a_policy_is_changed_for_a_live_token_and_its_secret_stays() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy()).unwrap();
        let mut wider = policy();
        wider.external_providers = true;
        let changed = set_policy(&db, &record.id, wider.clone()).unwrap();
        assert_eq!(changed.policy, wider);
        assert!(authenticate(&db, secret.expose()).unwrap().unwrap().policy.external_providers, "the next request sees it");
        let mut bad = policy();
        bad.rate_per_minute = 0;
        assert!(set_policy(&db, &record.id, bad).is_err());
        assert!(authenticate(&db, secret.expose()).unwrap().unwrap().policy.external_providers, "a policy that is not usable changes nothing");
        assert!(matches!(set_policy(&db, "nobody", policy()), Err(Error::NotFound(_))));
        revoke_id(&db, &record.id).unwrap();
        assert!(matches!(set_policy(&db, &record.id, policy()), Err(Error::NotFound(_))), "a revoked token is not given a policy");
    }

    /// The admin API names a token by its id, and a name that looks like
    /// another token's id does not take its place.
    #[test]
    fn revoking_by_id_does_not_take_a_name_for_an_id() {
        let db = Db::open_in_memory();
        let (first, _) = create(&db, "first", policy()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        let (_, _) = create(&db, &first.id, policy()).unwrap();
        let revoked = revoke_id(&db, &first.id).unwrap();
        assert_eq!(revoked.name, "first");
        assert!(matches!(revoke_id(&db, "second"), Err(Error::NotFound(_))), "only an id names a token here");
    }

    /// A token turned off is refused until it is turned on again, with the
    /// same secret; it keeps its name and its policy meanwhile, and can be revoked.
    #[test]
    fn a_token_turned_off_is_refused_and_turned_on_again_is_not() {
        let db = Db::open_in_memory();
        let (record, secret) = create(&db, "chat", policy()).unwrap();
        let (_, other) = create(&db, "other", policy()).unwrap();
        let off = set_disabled_of(&db, "chat", true).unwrap();
        let at = off.disabled_at.expect("it says since when");
        assert!(authenticate(&db, secret.expose()).unwrap().is_none(), "an off token is refused");
        assert!(authenticate(&db, other.expose()).unwrap().is_some(), "and the others are not touched");
        assert_eq!(set_disabled(&db, &record.id, true).unwrap().disabled_at, Some(at), "twice keeps the first time");
        assert!(create(&db, "chat", policy()).is_err(), "it keeps its name");
        let mut wider = policy();
        wider.external_providers = true;
        assert!(set_policy(&db, &record.id, wider).unwrap().disabled_at.is_some(), "its policy can be changed while it is off");
        let on = set_disabled(&db, &record.id, false).unwrap();
        assert_eq!(on.disabled_at, None);
        assert_eq!(authenticate(&db, secret.expose()).unwrap().unwrap().id, record.id, "the same secret works again");
        assert!(list(&db).unwrap().iter().all(|token| token.disabled_at.is_none()));
        set_disabled(&db, &record.id, true).unwrap();
        assert!(revoke_id(&db, &record.id).unwrap().revoked_at.is_some(), "an off token can be revoked");
        assert!(matches!(set_disabled(&db, &record.id, false), Err(Error::NotFound(_))), "a revoked token is not turned on");
        assert!(matches!(set_disabled(&db, "nobody", true), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_policy_that_is_not_usable_makes_no_token() {
        let db = Db::open_in_memory();
        let mut bad = policy();
        bad.rate_per_minute = 0;
        assert!(create(&db, "chat", bad).is_err());
        assert!(list(&db).unwrap().is_empty());
    }
}
