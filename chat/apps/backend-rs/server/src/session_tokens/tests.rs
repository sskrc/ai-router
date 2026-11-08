//! The short tokens: the narrowing, the key, the signature and what makes one
//! live (unit), and `POST`/`DELETE /v1/session-tokens` with what a short token
//! may and may not do over HTTP (the files, the end user, the origins, the log).
//! The turns a short token runs are `turns::tests::short`.

use super::*;
use crate::testing::{Answer, Env};
use axum::http::StatusCode;
use serde_json::{json, Value};

fn policy(text: &str) -> Policy {
    Policy::parse(text).unwrap()
}

fn narrowing(value: Value) -> Narrowing {
    serde_json::from_value(value).unwrap()
}

// ------------------------------------------------------------ the narrowing

/// What a short token does not narrow is its token's (its connections, tools,
/// servers, room and origins), but the confirmation it does not skip and the
/// admin's rights it never has; what it narrows is what both have, in the
/// token's order.
#[test]
fn a_narrowing_keeps_what_both_have() {
    let parent = policy(
        r#"{"connections": ["router", "cloud"], "skip_confirmation": true, "admin": true,
            "tools": {"providers": {"builtin:web": true, "builtin:agent": true}, "tools": {"http_request": false}},
            "mcp_servers": ["docs", "mail"], "files_bytes": 1000, "files_bytes_per_user": 100, "files_ttl_seconds": 600,
            "cors_origins": ["https://a.example", "https://b.example"], "rate_per_minute": 7, "concurrency": 2}"#,
    );
    let same = narrow(&parent, &Narrowing::default()).unwrap();
    assert!(!same.skip_confirmation && !same.admin, "a short token skips no click unless it says so, and is never an admin's");
    assert_eq!((same.connections.clone(), same.mcp_servers.clone(), same.cors_origins.clone()), (parent.connections.clone(), parent.mcp_servers.clone(), parent.cors_origins.clone()));
    assert_eq!((same.files_bytes, same.files_bytes_per_user, same.files_ttl_seconds), (1000, Some(100), 600));
    assert_eq!(same.access(), parent.access(), "its tools are the token's");
    assert_eq!((same.rate_per_minute, same.concurrency), (7, 2), "the counts are the token's, never narrowed");

    let narrowed = narrow(
        &parent,
        &narrowing(json!({"connections": ["cloud", "router"], "skip_confirmation": true, "tools": {"providers": {"builtin:web": true}, "tools": {"web_search": false}},
                          "mcp_servers": ["mail"], "files_bytes": 40, "files_ttl_seconds": 60, "cors_origins": ["https://b.example"]})),
    )
    .unwrap();
    assert_eq!(narrowed.connections, ["router", "cloud"], "the token's order");
    assert!(narrowed.skip_confirmation, "said, and the token may");
    let access = narrowed.access();
    assert!(access.has_provider("builtin:web") && !access.has_provider("builtin:agent") && !access.has_tool("builtin:web", "web_search") && !access.has_tool("builtin:web", "http_request"));
    assert!(access.has_provider("mcp:mail") && !access.has_provider("mcp:docs"));
    assert_eq!((narrowed.files_bytes, narrowed.files_bytes_per_user, narrowed.files_ttl_seconds), (1000, Some(40), 60), "the user's room is narrowed, the token's is the token's");
    assert_eq!(narrowed.cors_origins, ["https://b.example"]);
    let ordered = narrow(&parent, &narrowing(json!({"mcp_servers": ["mail", "docs", "mail"], "cors_origins": ["https://b.example", "https://a.example", "https://b.example"]}))).unwrap();
    assert_eq!((ordered.mcp_servers, ordered.cors_origins), (vec!["docs".to_string(), "mail".to_string()], vec!["https://a.example".to_string(), "https://b.example".to_string()]), "the token's order, each once");
    assert_eq!((same.concurrency_per_user, same.user_concurrency()), (None, 2), "the token's for one user");
    assert_eq!(narrow(&parent, &narrowing(json!({"concurrency_per_user": 1}))).unwrap().user_concurrency(), 1);
    let none = narrow(&parent, &narrowing(json!({"connections": [], "tools": {}, "mcp_servers": [], "cors_origins": []}))).unwrap();
    assert!(none.connections.is_empty() && none.mcp_servers.is_empty() && none.cors_origins.is_empty());
    assert!(!none.access().has_provider("builtin:web") && !none.access().has_provider("builtin:agent"), "a grant that names nothing keeps nothing");
}

/// A narrowing that asks for more than the token has is refused by the field it
/// asks in, never read as narrower.
#[test]
fn a_narrowing_that_widens_is_refused_by_its_field() {
    let parent = policy(
        r#"{"connections": ["router"], "tools": {"providers": {"builtin:web": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs"],
            "files_bytes": 1000, "files_bytes_per_user": 100, "files_ttl_seconds": 600, "cors_origins": ["https://a.example"]}"#,
    );
    for (asked, field) in [
        (json!({"connections": ["cloud"]}), "connections"),
        (json!({"connections": ["router", "cloud"]}), "connections"),
        (json!({"skip_confirmation": true}), "skip_confirmation"),
        (json!({"tools": {"providers": {"builtin:code": true}}}), "tools"),
        (json!({"tools": {"providers": {"builtin:web": true}, "tools": {"http_request": true}}}), "tools"),
        (json!({"tools": {"providers": {"mcp:mail": true}}}), "tools"),
        (json!({"mcp_servers": ["mail"]}), "mcp_servers"),
        (json!({"files_bytes": 101}), "files_bytes"),
        (json!({"files_bytes": 1000}), "files_bytes"),
        (json!({"files_ttl_seconds": 601}), "files_ttl_seconds"),
        (json!({"cors_origins": ["https://evil.example"]}), "cors_origins"),
        (json!({"cors_origins": ["https://a.example/"]}), "cors_origins"),
        (json!({"concurrency_per_user": 3}), "concurrency_per_user"),
    ] {
        assert_eq!(narrow(&parent, &narrowing(asked.clone())), Err(Widens(field)), "{asked}");
    }
    assert!(narrow(&parent, &narrowing(json!({"files_bytes": 100, "files_ttl_seconds": 600}))).is_ok(), "as much as the token gives one user");
    // What is not a narrowing at all, whatever the token.
    for text in [r#"{"tools": ["builtin:web"]}"#, r#"{"files_bytes": -1}"#, r#"{"files_bytes": "10"}"#, r#"{"files_bytes": 18446744073709551616}"#, r#"{"models": ["m"]}"#, r#"{"rate_per_minute": 1}"#, r#"{"concurrency": 1}"#, r#"{"skip_confirmation": "yes"}"#] {
        assert!(serde_json::from_str::<Narrowing>(text).is_err(), "{text} was read");
    }
    assert!(!narrowing(json!({"tools": {"providers": {"builtin:files": false}}})).problems().is_empty(), "a provider the chat has not got");
    assert!(!narrowing(json!({"files_ttl_seconds": 0})).problems().is_empty());
    assert!(!narrowing(json!({"concurrency_per_user": 0})).problems().is_empty());
    assert!(serde_json::from_str::<Narrowing>(r#"{"concurrency_per_user": -1}"#).is_err());
    assert!(narrowing(json!({"tools": {"providers": {"builtin:web": false}}})).problems().is_empty());
}

// ------------------------------------------------------- the key and the tag

/// HKDF-SHA256 as RFC 5869 says it (its first test, the first block).
#[test]
fn the_key_is_derived_as_rfc_5869_says() {
    let okm = hkdf(&(0u8..=0x0c).collect::<Vec<_>>(), &[0x0b; 22], &(0xf0u8..=0xf9).collect::<Vec<_>>());
    assert_eq!(hex::encode(okm), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf");
}

/// The key is made once, whoever makes it first (two connections at once, as
/// the server and the CLI are), kept in `chat.db`, and what signs is derived
/// from it, never the secret itself; no `Debug` says it.
#[test]
fn the_key_is_made_once_and_signs_as_itself_alone() {
    let dir = crate::db::test_dir();
    let (one, two) = (Db::open(&dir).unwrap(), Db::open(&dir).unwrap());
    assert!(one.with(|conn| signing_key(conn, false)).unwrap().is_none(), "none until it is wanted");
    let made: Vec<(u64, [u8; KEY_BYTES])> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8).map(|at| {
            let db = if at % 2 == 0 { one.clone() } else { two.clone() };
            scope.spawn(move || db.with(|conn| signing_key(conn, true)).unwrap().map(|(generation, key)| (generation, key.0)).unwrap())
        }).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    assert!(made.windows(2).all(|pair| pair[0] == pair[1]) && made[0].0 == 1, "one key, generation 1");
    let (rows, secret): (i64, Vec<u8>) = one.with(|conn| Ok(conn.query_row("SELECT COUNT(*), MAX(value) FROM secrets", [], |row| Ok((row.get(0)?, row.get(1)?)))?)).unwrap();
    assert_eq!(rows, 1);
    assert_ne!(secret, made[0].1.to_vec(), "what signs is derived from the secret, never the secret");
    assert_eq!(SigningKey::of_secret(&secret).0, made[0].1);
    let (_, key) = one.with(|conn| signing_key(conn, false)).unwrap().unwrap();
    assert_eq!(format!("{key:?}"), "SigningKey(..)");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A live token for the unit tests, and a short token of it made at `now`.
fn token_of(db: &Db, text: &str) -> TokenRecord {
    tokens::create(db, "app", policy(text), None).unwrap().0
}

fn made(db: &Db, token: &TokenRecord, user: &str, ttl: i64, narrowing: Narrowing) -> Made {
    let now = now_ms();
    issue(db, &token.id, user, now / 1000 + ttl, narrowing, 32, now).unwrap().unwrap()
}

/// `claims` signed with `db`'s key, as the server would sign them (to make what
/// it would never make).
fn signed(db: &Db, claims: &Claims) -> String {
    let (_, key) = db.with(|conn| signing_key(conn, true)).unwrap().unwrap();
    sign(&key, claims)
}

/// A claim changed (its narrowing taken away) and encoded again, under the tag of
/// the token it came from: the start of the token and the tag are the same, and
/// the narrowing is what only the tag keeps (the row does not hold it).
#[test]
fn a_claim_changed_under_its_old_tag_is_refused() {
    let db = Db::open_in_memory();
    let token = token_of(&db, r#"{"tools": {"providers": {"builtin:agent": true}}}"#);
    let good = made(&db, &token, "alice", 600, narrowing(json!({"tools": {}})));
    let (signed, tag) = good.token.rsplit_once('.').unwrap();
    let payload = signed.strip_prefix("aics_1.").unwrap();
    let text = String::from_utf8(URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
    let at = text.find(",\"n\":").expect("n is last");
    let wider = format!("{},\"n\":{{}}}}", &text[..at]);
    let forged = format!("aics_1.{}.{tag}", URL_SAFE_NO_PAD.encode(&wider));
    assert_eq!(&forged[..27], &good.token[..27], "the same start");
    assert!(verify(&db, &forged).unwrap().is_none(), "widened under the old tag");
    // Every field changed, under the old tag.
    let claims: Value = serde_json::from_str(&text).unwrap();
    for (field, changed) in [("i", json!("0".repeat(32))), ("t", json!("000000000000")), ("u", json!("bob")), ("e", json!(claims["e"].as_i64().unwrap() + 1)), ("g", json!(2)), ("n", json!({"tools": {"providers": {"builtin:agent": true}}}))] {
        let mut other = claims.clone();
        other[field] = changed;
        let forged = format!("aics_1.{}.{tag}", URL_SAFE_NO_PAD.encode(other.to_string()));
        assert!(verify(&db, &forged).unwrap().is_none(), "{field} changed under the old tag");
    }
    // Every character of the claims changed, one at a time: its start, its middle, its end.
    let chars: Vec<char> = payload.chars().collect();
    for at in 0..chars.len() {
        let mut changed = chars.clone();
        changed[at] = if changed[at] == 'A' { 'B' } else { 'A' };
        let forged = format!("aics_1.{}.{tag}", changed.into_iter().collect::<String>());
        assert!(verify(&db, &forged).unwrap().is_none(), "the character at {at} of {} changed", chars.len());
    }
    assert!(verify(&db, &good.token).unwrap().is_some());
}

fn claims_of(made: &Made, token: &TokenRecord, user: &str) -> Claims {
    Claims { i: made.id.clone(), t: token.id.clone(), u: user.to_string(), e: made.expires_at, g: 1, n: Narrowing::default() }
}

/// What this server signed with its key of now, as it signed it, and nothing
/// else: a changed claim, a changed or cut tag, another form, another server's
/// key, the secret itself as the key, a claim the server never writes, a
/// signature without its row, or a token too long.
#[test]
fn a_short_token_is_one_this_server_signed_and_nothing_else() {
    let db = Db::open_in_memory();
    let token = token_of(&db, r#"{"files_bytes": 10}"#);
    let good = made(&db, &token, "alice", 600, Narrowing::default());
    let found = verify(&db, &good.token).unwrap().expect("a short token it made");
    assert_eq!((found.id.as_str(), found.own_end_user(), found.short.as_ref().map(|short| short.id.as_str())), (token.id.as_str(), Some("alice"), Some(good.id.as_str())));
    assert!(good.token.starts_with("aics_1.") && good.token.matches('.').count() == 2 && good.token.len() < 400, "{}", good.token.len());

    let (signing, tag) = good.token.rsplit_once('.').unwrap();
    let payload = signing.strip_prefix("aics_1.").unwrap();
    let flip = |text: &str, at: usize| -> String {
        let mut chars: Vec<char> = text.chars().collect();
        chars[at] = if chars[at] == 'A' { 'B' } else { 'A' };
        chars.into_iter().collect()
    };
    let refused = |presented: &str| verify(&db, presented).unwrap().is_none();
    let mut forged = vec![
        format!("aics_1.{}.{tag}", flip(payload, 3)),
        format!("aics_1.{}.{tag}", flip(payload, payload.len() - 1)),
        format!("{signing}.{}", flip(tag, 0)),
        format!("{signing}.{}", flip(tag, tag.len() - 1)),
        format!("{signing}.{}", &tag[..tag.len() - 2]),
        format!("{signing}.{tag}A"),
        format!("{signing}.{tag}.{tag}"),
        format!("{signing}."),
        signing.to_string(),
        format!("aics_2.{payload}.{tag}"),
        format!("aics_.{payload}.{tag}"),
        format!("AICS_1.{payload}.{tag}"),
        format!("aic_1.{payload}.{tag}"),
        format!("aics_1.{payload}={tag}"),
        format!("aics_1.{payload}.{tag}="),
        format!("aics_1.{payload}.{}", URL_SAFE_NO_PAD.encode([0u8; KEY_BYTES])),
        good.token.to_uppercase(),
        format!(" {}", good.token),
    ];
    // The same claims and form under another key: another server's, the secret itself, a key of nothing.
    let other = Db::open_in_memory();
    forged.push(signed(&other, &claims_of(&good, &token, "alice")));
    let secret: Vec<u8> = db.with(|conn| Ok(conn.query_row("SELECT value FROM secrets", [], |row| row.get(0))?)).unwrap();
    let raw = SigningKey(secret.try_into().unwrap());
    forged.push(sign(&raw, &claims_of(&good, &token, "alice")));
    forged.push(sign(&SigningKey([0; KEY_BYTES]), &claims_of(&good, &token, "alice")));
    // Another form signed with the key: the version is in what is signed.
    let (_, key) = db.with(|conn| signing_key(conn, false)).unwrap().unwrap();
    let other_form = format!("aics_2.{payload}");
    forged.push(format!("{other_form}.{}", key.tag(&other_form)));
    // Claims the server never writes, signed with its key: a field more, a field less, another end user, a later end.
    let body = |value: Value| {
        let payload = URL_SAFE_NO_PAD.encode(value.to_string());
        let signed = signed_part(&payload);
        format!("{signed}.{}", key.tag(&signed))
    };
    let mut wider = serde_json::to_value(claims_of(&good, &token, "alice")).unwrap();
    wider["admin"] = json!(true);
    forged.push(body(wider));
    let mut less = serde_json::to_value(claims_of(&good, &token, "alice")).unwrap();
    less.as_object_mut().unwrap().remove("g");
    forged.push(body(less));
    forged.push(sign(&key, &claims_of(&good, &token, "bob")));
    forged.push(sign(&key, &Claims { e: good.expires_at + 3600, ..claims_of(&good, &token, "alice") }));
    // A signature alone is not a short token: one the server signed but never made has no row.
    forged.push(sign(&key, &Claims { i: "f".repeat(32), ..claims_of(&good, &token, "alice") }));
    // Too long to be one, its signature good or not.
    forged.push(sign(&key, &Claims { u: "x".repeat(MAX_CHARS), ..claims_of(&good, &token, "alice") }));
    for presented in &forged {
        assert!(refused(presented), "taken: {presented}");
    }
    assert!(forged.len() > 25);
    assert!(verify(&db, &good.token).unwrap().is_some(), "the one it made still is");
    // An admin's token is not a short token, nor a short token an admin's.
    assert!(tokens::authenticate(&db, &good.token).unwrap().is_none());
}

/// A short token is checked again at each request against what it stands on:
/// its end, its row (revoked alone, with its user's, with its token), its token
/// (revoked, or narrowed below what the short token asked), and the key's
/// generation (rotated).
#[test]
fn what_a_short_token_stands_on_is_looked_at_each_time() {
    let db = Db::open_in_memory();
    let token = token_of(&db, r#"{"files_bytes": 1000, "files_bytes_per_user": 100}"#);
    let asked = made(&db, &token, "alice", 600, narrowing(json!({"files_bytes": 80})));
    let plain = made(&db, &token, "alice", 600, Narrowing::default());
    assert_eq!(verify(&db, &asked.token).unwrap().unwrap().policy.files_bytes_per_user, Some(80));

    // Ran out: the claim's end is what is signed; a row that says otherwise does not stand for it.
    let (_, key) = db.with(|conn| signing_key(conn, false)).unwrap().unwrap();
    let past = made(&db, &token, "alice", 600, Narrowing::default());
    db.with(|conn| Ok(conn.execute("UPDATE session_tokens SET expires_at = ?1 WHERE id = ?2", params![now_ms() - 1000, past.id])?)).unwrap();
    assert!(verify(&db, &past.token).unwrap().is_none(), "its row says it ran out");
    let old = Claims { e: now_ms() / 1000 - 1, ..claims_of(&past, &token, "alice") };
    db.with(|conn| Ok(conn.execute("UPDATE session_tokens SET expires_at = ?1 WHERE id = ?2", params![old.e * 1000, past.id])?)).unwrap();
    assert!(verify(&db, &sign(&key, &old)).unwrap().is_none(), "ran out by its claim");

    // The token narrowed below what one asked: that one is refused, the other narrowed as the token is now.
    tokens::set_policy(&db, &token.id, policy(r#"{"files_bytes": 1000, "files_bytes_per_user": 50}"#)).unwrap();
    assert!(verify(&db, &asked.token).unwrap().is_none(), "it asked for more than the token has now");
    assert_eq!(verify(&db, &plain.token).unwrap().unwrap().policy.files_bytes_per_user, Some(50));

    // Revoked alone: its row goes; the other of the same user stays.
    let third = made(&db, &token, "alice", 600, Narrowing::default());
    db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE id = ?1", [&third.id])?)).unwrap();
    assert!(verify(&db, &third.token).unwrap().is_none() && verify(&db, &plain.token).unwrap().is_some());

    // The key rotated: every one made before, and no row is left; a new one is good.
    assert_eq!(rotate_key(&db).unwrap(), 2);
    assert!(verify(&db, &plain.token).unwrap().is_none());
    let rows: i64 = db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM session_tokens", [], |row| row.get(0))?)).unwrap();
    assert_eq!(rows, 0);
    let fresh = made(&db, &token, "alice", 600, Narrowing::default());
    assert!(verify(&db, &fresh.token).unwrap().is_some());
    // A token of the old generation signed with the new key is not one either.
    let (generation, key) = db.with(|conn| signing_key(conn, false)).unwrap().unwrap();
    assert_eq!(generation, 2);
    assert!(verify(&db, &sign(&key, &Claims { g: 1, ..claims_of(&fresh, &token, "alice") })).unwrap().is_none());

    // The token revoked: every short token of it, and their rows.
    tokens::revoke(&db, &token.id).unwrap();
    assert!(verify(&db, &fresh.token).unwrap().is_none());
    let rows: i64 = db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM session_tokens", [], |row| row.get(0))?)).unwrap();
    assert_eq!(rows, 0);
    assert_eq!(issue(&db, &token.id, "alice", now_ms() / 1000 + 60, Narrowing::default(), 32, now_ms()).unwrap().err(), Some(NotMade::Revoked));
}

/// A turn begun with a short token is held by it until the short token is
/// revoked (by its id, with its user's, by the key's rotation) or its token is,
/// before its end or after it: one that only ran out holds (it was good when the
/// turn began), and its row stays for the turn a day past its end.
#[test]
fn a_short_token_holds_its_turn_until_it_is_revoked() {
    let db = Db::open_in_memory();
    let token = token_of(&db, "{}");
    // Each made, then taken past its end (its row says so, and its claim).
    let ended = |user: &str| {
        let one = made(&db, &token, user, 600, Narrowing::default());
        let short = verify(&db, &one.token).unwrap().unwrap().short.unwrap();
        let end = now_ms() / 1000 - 1;
        db.with(|conn| Ok(conn.execute("UPDATE session_tokens SET expires_at = ?1 WHERE id = ?2", params![end * 1000, short.id])?)).unwrap();
        ShortToken { expires_at: end, ..short }
    };
    let live = verify(&db, &made(&db, &token, "alice", 600, Narrowing::default()).token).unwrap().unwrap().short.unwrap();
    assert!(still_holds(&db, &token.id, &live));
    let ran_out = ended("alice");
    assert!(still_holds(&db, &token.id, &ran_out), "only ran out: the turn goes on");
    assert_eq!(sweep(&db, now_ms()).unwrap(), 0, "its row is kept for its turns");
    assert!(still_holds(&db, &token.id, &ran_out));
    db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE id = ?1", [&ran_out.id])?)).unwrap();
    assert!(!still_holds(&db, &token.id, &ran_out), "revoked by its id after its end: the turn ends");
    let by_user = ended("bob");
    db.with(|conn| Ok(conn.execute("DELETE FROM session_tokens WHERE token = ?1 AND end_user = 'bob'", [&token.id])?)).unwrap();
    assert!(!still_holds(&db, &token.id, &by_user), "revoked with its user's after its end");
    let rotated = ended("carol");
    rotate_key(&db).unwrap();
    assert!(!still_holds(&db, &token.id, &rotated) && !still_holds(&db, &token.id, &live), "the key rotated, before the end and after it");
    let last = ended("dave");
    assert!(still_holds(&db, &token.id, &last));
    assert_eq!(sweep(&db, now_ms() + KEPT_AFTER_END_MS).unwrap(), 1, "a day past its end, its row goes");
    assert!(!still_holds(&db, &token.id, &last), "and a turn it began a day ago with it");
    let again = ended("erin");
    tokens::revoke(&db, &token.id).unwrap();
    assert!(!still_holds(&db, &token.id, &again), "its token revoked");
}

/// An end user has no more short tokens that have not run out than the policy
/// says, however many are asked for at once; another user has their own count;
/// one that ran out or was revoked makes room.
#[test]
fn one_user_holds_no_more_short_tokens_than_the_policy_says() {
    let dir = crate::db::test_dir();
    let db = Db::open(&dir).unwrap();
    let token = token_of(&db, "{}");
    let now = now_ms();
    let ask = |user: &str, at: i64, ends: i64| issue(&db, &token.id, user, ends, Narrowing::default(), 3, at).unwrap();
    // Sixteen at once, through two connections: three are made.
    let other = Db::open(&dir).unwrap();
    let made: usize = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..16)
            .map(|at| {
                let (db, id) = (if at % 2 == 0 { db.clone() } else { other.clone() }, token.id.clone());
                scope.spawn(move || issue(&db, &id, "alice", now / 1000 + 600, Narrowing::default(), 3, now).unwrap().is_ok())
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).filter(|made| *made).count()
    });
    assert_eq!(made, 3);
    assert_eq!(ask("alice", now, now / 1000 + 600).err(), Some(NotMade::TooMany));
    assert!(ask("bob", now, now / 1000 + 600).is_ok(), "another user's own count");
    // One ran out: it is not counted (its row stays for its turns), so there is room for one.
    db.with(|conn| Ok(conn.execute("UPDATE session_tokens SET expires_at = ?1 WHERE id = (SELECT id FROM session_tokens WHERE end_user = 'alice' LIMIT 1)", [now - 1])?)).unwrap();
    assert!(ask("alice", now, now / 1000 + 600).is_ok());
    assert_eq!(ask("alice", now, now / 1000 + 600).err(), Some(NotMade::TooMany));
    let rows: i64 = db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM session_tokens WHERE end_user = 'alice'", [], |row| row.get(0))?)).unwrap();
    assert_eq!(rows, 4, "the row of the one that ran out is kept");
    // Later every one has ended: none is counted, though every row is still there; a day after, the sweep takes them.
    let later = now + 1_000_000;
    assert_eq!(sweep(&db, later).unwrap(), 0, "kept a day past their end");
    for _ in 0..3 {
        assert!(ask("alice", later, later / 1000 + 600).is_ok(), "rows that ended are not counted");
    }
    assert_eq!(ask("alice", later, later / 1000 + 600).err(), Some(NotMade::TooMany));
    assert_eq!(sweep(&db, later + KEPT_AFTER_END_MS).unwrap(), 5, "every one that ended a day before");
    std::fs::remove_dir_all(dir).unwrap();
}

// ------------------------------------------------------------------ over HTTP

const APP: &str = r#"{"connections": [], "files_bytes": 4096, "files_bytes_per_user": 1024, "files_ttl_seconds": 600, "session_tokens_per_user": 2,
                      "tools": {"providers": {"builtin:agent": true}}, "cors_origins": ["https://a.example", "https://b.example"]}"#;

async fn mint(env: &Env, token: &str, body: Value) -> Answer {
    env.post_json(token, "/v1/session-tokens", &[], body).await
}

/// A short token for `user`, narrowed by `narrow`.
async fn short_for(env: &Env, token: &str, user: &str, narrow: Value) -> String {
    let answer = mint(env, token, json!({"end_user": user, "narrow": narrow})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    answer.json()["token"].as_str().unwrap().to_string()
}

/// An app's server makes a short token for a user; the token is said once, with
/// its id, end and user, and it works as that user's: the user's files, by
/// whatever header names the same user, and never another's.
#[tokio::test]
async fn a_short_token_is_made_and_acts_as_its_user() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let answer = mint(&env, &app, json!({"end_user": " さくら ", "ttl_seconds": 600})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let made = answer.json();
    let short = made["token"].as_str().unwrap().to_string();
    assert!(short.starts_with("aics_1."), "{short}");
    assert_eq!((made["end_user"].as_str(), made["ttl_seconds"].as_u64()), (Some("さくら"), Some(600)));
    assert!((made["expires_at"].as_i64().unwrap() - now_ms() / 1000 - 600).abs() <= 2);
    assert_eq!(made["id"].as_str().map(str::len), Some(32));
    assert_eq!(answer.header("cache-control").as_deref(), Some("no-store"));
    let response = Response { token: short.clone(), id: "x".into(), end_user: "u".into(), expires_at: 1, ttl_seconds: 1 };
    assert!(!format!("{response:?}").contains(&short), "{response:?}");

    // The user's own files: no header, the same name (as it is, or percent-encoded), but not another's.
    let kept = env.upload(&short, None, "a.txt", b"hello").await;
    let sakura = "%E3%81%95%E3%81%8F%E3%82%89";
    let path = format!("/v1/files/{kept}");
    assert_eq!(env.get(&short, &path).await.status, StatusCode::OK, "its user's, named by nobody");
    assert_eq!(env.send(&short, "GET", &path, &[("x-ai-end-user", sakura)], None, Vec::new()).await.status, StatusCode::OK, "named as its own");
    for (method, at) in [("GET", path.as_str()), ("GET", "/v1/files"), ("DELETE", path.as_str())] {
        let refused = env.send(&short, method, at, &[("x-ai-end-user", "bob")], None, Vec::new()).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "end_user_mismatch"), "a page cannot name another user: {method} {at}");
    }
    let refused = env.send(&short, "POST", "/v1/files", &[("x-ai-end-user", "bob")], Some("multipart/form-data; boundary=b"), b"--b--\r\n".to_vec()).await;
    assert_eq!(refused.code(), "end_user_mismatch", "nor keep a file as another");
    // The app sees the user's file under the user's name, not as its own; another user's short token does not.
    assert_eq!(env.send(&app, "GET", &format!("/v1/files/{kept}"), &[("x-ai-end-user", sakura)], None, Vec::new()).await.status, StatusCode::OK);
    assert_eq!(env.get(&app, &format!("/v1/files/{kept}")).await.code(), "file_not_found");
    let bob = short_for(&env, &app, "bob", json!({})).await;
    assert_eq!(env.get(&bob, &format!("/v1/files/{kept}")).await.code(), "file_not_found");
    assert_eq!(env.send(&bob, "DELETE", &format!("/v1/files/{kept}"), &[], None, Vec::new()).await.code(), "file_not_found");
    assert_eq!(env.get(&bob, "/v1/files").await.json()["data"], json!([]));
}

/// A short token makes no short token and revokes none: only a token an admin
/// made does.
#[tokio::test]
async fn a_short_token_makes_and_revokes_no_short_token() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let short = short_for(&env, &app, "alice", json!({})).await;
    let id = mint(&env, &app, json!({"end_user": "alice"})).await.json()["id"].as_str().unwrap().to_string();
    for (method, path) in [("POST", "/v1/session-tokens".to_string()), ("DELETE", format!("/v1/session-tokens/{id}")), ("DELETE", "/v1/session-tokens?end_user=alice".to_string())] {
        let body = if method == "POST" { json!({"end_user": "alice"}).to_string().into_bytes() } else { Vec::new() };
        let answer = env.send(&short, method, &path, &[], Some("application/json"), body).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::FORBIDDEN, "session_token_not_allowed"), "{method} {path}");
    }
    assert_eq!(env.get(&short, "/v1/files").await.status, StatusCode::OK, "both are still good");
}

/// What a request for a short token must be: its form, its user, its time, and
/// nothing wider than the token.
#[tokio::test]
async fn a_request_for_a_short_token_is_held_to_its_form() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let code = |answer: Answer| (answer.status, answer.code());
    let bad = |code: &str| (StatusCode::BAD_REQUEST, code.to_string());
    let not_json = env.send(&app, "POST", "/v1/session-tokens", &[], Some("application/json"), b"{".to_vec()).await;
    assert_eq!(code(not_json), bad("invalid_session_token_request"));
    for (body, expected) in [
        (json!({}), "invalid_session_token_request"),
        (json!({"end_user": "a", "extra": 1}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"tools": ["builtin:agent"]}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"files_bytes": -1}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"files_bytes": "1"}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"models": ["m"]}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"rate_per_minute": 1}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"tools": {"providers": {"builtin:files": false}}}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "narrow": {"files_ttl_seconds": 0}}), "invalid_session_token_request"),
        (json!({"end_user": "a", "ttl_seconds": -5}), "invalid_session_token_request"),
        (json!({"end_user": "  "}), "invalid_end_user"),
        (json!({"end_user": "a\nb"}), "invalid_end_user"),
        (json!({"end_user": "x".repeat(257)}), "invalid_end_user"),
        (json!({"end_user": "a", "ttl_seconds": 0}), "invalid_ttl"),
        (json!({"end_user": "a", "ttl_seconds": 86401}), "invalid_ttl"),
        (json!({"end_user": "a", "narrow": {"skip_confirmation": true}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"connections": ["router"]}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"tools": {"providers": {"builtin:web": true}}}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"mcp_servers": ["docs"]}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"files_bytes": 1025}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"files_ttl_seconds": 601}}), "narrowing_widens"),
        (json!({"end_user": "a", "narrow": {"cors_origins": ["https://c.example"]}}), "narrowing_widens"),
    ] {
        assert_eq!(code(mint(&env, &app, body.clone()).await), bad(expected), "{body}");
    }
    assert_eq!(mint(&env, &app, json!({"end_user": "a", "ttl_seconds": 86400, "narrow": {"files_bytes": 1024, "skip_confirmation": false}})).await.status, StatusCode::OK);
    let rows: i64 = env.db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM session_tokens", [], |row| row.get(0))?)).unwrap();
    assert_eq!(rows, 1, "nothing refused was made");
}

/// One user has no more live short tokens than the policy says (429, with a
/// time to wait); another user has their own; a token makes no more in a minute
/// than its rate, apart from its turns.
#[tokio::test]
async fn short_tokens_are_held_to_their_count_and_their_minute() {
    let env = Env::alone();
    let app = env.token("app", APP);
    short_for(&env, &app, "alice", json!({})).await;
    short_for(&env, &app, "alice", json!({})).await;
    let third = mint(&env, &app, json!({"end_user": "alice"})).await;
    assert_eq!((third.status, third.code().as_str(), third.header("retry-after").as_deref()), (StatusCode::TOO_MANY_REQUESTS, "too_many_session_tokens", Some("30")));
    short_for(&env, &app, "bob", json!({})).await;

    let slow = env.token("slow", r#"{"rate_per_minute": 2}"#);
    short_for(&env, &slow, "a", json!({})).await;
    short_for(&env, &slow, "b", json!({})).await;
    let third = mint(&env, &slow, json!({"end_user": "c"})).await;
    assert_eq!((third.status, third.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
    assert!(third.header("retry-after").is_some());
    let slow_id = crate::tokens::list(&env.db).unwrap().into_iter().find(|token| token.name == "slow").unwrap().id;
    assert!(env.state.limits.admit(&slow_id, 2).is_ok(), "the token's turns have a minute of their own");
}

/// The app revokes one short token by its id, every one of a user's, or (the
/// admin) every one of its token's by revoking it; the key's rotation ends them
/// all. A revoked one is refused at its next request with the same 401 as a
/// token that never was.
#[tokio::test]
async fn short_tokens_are_revoked_one_by_one_by_user_and_with_their_token() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let other = env.token("other", APP);
    let first = mint(&env, &app, json!({"end_user": "alice"})).await.json();
    let (short, id) = (first["token"].as_str().unwrap().to_string(), first["id"].as_str().unwrap().to_string());
    let second = short_for(&env, &app, "alice", json!({})).await;
    let bob = short_for(&env, &app, "bob", json!({})).await;

    assert_eq!(env.send(&other, "DELETE", &format!("/v1/session-tokens/{id}"), &[], None, Vec::new()).await.code(), "session_token_not_found", "another token's");
    let revoked = env.send(&app, "DELETE", &format!("/v1/session-tokens/{id}"), &[], None, Vec::new()).await;
    assert_eq!((revoked.status, revoked.json()["revoked"].as_u64()), (StatusCode::OK, Some(1)));
    let refused = env.get(&short, "/v1/files").await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"));
    assert_eq!(env.get(&second, "/v1/files").await.status, StatusCode::OK, "the user's other one stays");
    assert_eq!(env.send(&app, "DELETE", &format!("/v1/session-tokens/{id}"), &[], None, Vec::new()).await.code(), "session_token_not_found", "nothing to revoke twice");

    for query in ["", "?end_user=", "?end_user=%0A", "?end_user=alice&end_user=bob", "?user=alice"] {
        let answer = env.send(&app, "DELETE", &format!("/v1/session-tokens{query}"), &[], None, Vec::new()).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{query}");
    }
    let by_user = env.send(&app, "DELETE", "/v1/session-tokens?end_user=alice", &[], None, Vec::new()).await;
    assert_eq!(by_user.json()["revoked"].as_u64(), Some(1));
    assert_eq!(env.get(&second, "/v1/files").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(env.get(&bob, "/v1/files").await.status, StatusCode::OK, "another user's stays");

    crate::tokens::revoke(&env.db, "app").unwrap();
    assert_eq!(env.get(&bob, "/v1/files").await.status, StatusCode::UNAUTHORIZED, "the token revoked takes its short tokens");
    let kept = short_for(&env, &other, "carol", json!({})).await;
    rotate_key(&env.db).unwrap();
    assert_eq!(env.get(&kept, "/v1/files").await.status, StatusCode::UNAUTHORIZED, "the key rotated ends every short token");
    assert_eq!(env.get(&short_for(&env, &other, "carol", json!({})).await, "/v1/files").await.status, StatusCode::OK, "and a new one is good");
}

/// A name revoked by `?end_user=` is read as a header's is: a `+` is a `+` (not a
/// space, as a form would read it), and a name percent-encoded is the name.
#[tokio::test]
async fn a_revocations_name_is_read_as_a_headers() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let plus = short_for(&env, &app, "a+b@example.com", json!({})).await;
    let spaced = short_for(&env, &app, "a b@example.com", json!({})).await;
    let header = env.send(&plus, "GET", "/v1/files", &[("x-ai-end-user", "a+b@example.com")], None, Vec::new()).await;
    assert_eq!(header.status, StatusCode::OK, "the header reads + as +");
    let raw = env.send(&app, "DELETE", "/v1/session-tokens?end_user=a+b@example.com", &[], None, Vec::new()).await;
    assert_eq!(raw.json()["revoked"].as_u64(), Some(1), "{}", raw.text());
    assert_eq!(env.get(&plus, "/v1/files").await.status, StatusCode::UNAUTHORIZED, "revoked by the name it was made for");
    assert_eq!(env.get(&spaced, "/v1/files").await.status, StatusCode::OK, "not another user's");
    let encoded = env.send(&app, "DELETE", "/v1/session-tokens?end_user=a%20b%40example.com", &[], None, Vec::new()).await;
    assert_eq!(encoded.json()["revoked"].as_u64(), Some(1));
    assert_eq!(env.get(&spaced, "/v1/files").await.status, StatusCode::UNAUTHORIZED);
}

/// Every short token that is refused is refused with the same answer, whatever
/// is wrong with it (run out, revoked, a forged tag, not one): what is wrong is
/// not told.
#[tokio::test]
async fn every_refusal_of_a_short_token_is_the_same_answer() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let good = mint(&env, &app, json!({"end_user": "alice", "ttl_seconds": 1})).await.json();
    let revoked = mint(&env, &app, json!({"end_user": "bob"})).await.json();
    env.send(&app, "DELETE", &format!("/v1/session-tokens/{}", revoked["id"].as_str().unwrap()), &[], None, Vec::new()).await;
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let short = good["token"].as_str().unwrap();
    let (signed, tag) = short.rsplit_once('.').unwrap();
    let forged = format!("{signed}.{}", tag.chars().rev().collect::<String>());
    let mut answers = Vec::new();
    for presented in [short, revoked["token"].as_str().unwrap(), forged.as_str(), "aics_1.x.y", "aic_nope"] {
        let answer = env.get(presented, "/v1/files").await;
        answers.push((answer.status, answer.text()));
    }
    assert_eq!(answers[0].0, StatusCode::UNAUTHORIZED);
    assert!(answers.windows(2).all(|pair| pair[0] == pair[1]), "{answers:?}");
}

/// A short token's user keeps no more than the narrowing said; the token's room,
/// which all its users share, stays the token's.
#[tokio::test]
async fn a_short_tokens_room_is_what_it_was_narrowed_to() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let small = short_for(&env, &app, "alice", json!({"files_bytes": 10})).await;
    let wide = short_for(&env, &app, "bob", json!({})).await;
    let form = |bytes: &[u8]| {
        let mut body = b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.bin\"\r\n\r\n".to_vec();
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n--b--\r\n");
        body
    };
    let up = |token: String, bytes: Vec<u8>| {
        let env = &env;
        async move { env.send(&token, "POST", "/v1/files", &[], Some("multipart/form-data; boundary=b"), form(&bytes)).await }
    };
    assert_eq!(up(small.clone(), vec![1; 10]).await.status, StatusCode::OK);
    assert_eq!(up(small.clone(), vec![2; 1]).await.code(), "files_full", "the room it was narrowed to");
    assert_eq!(up(wide.clone(), vec![3; 1000]).await.status, StatusCode::OK, "another user's room is the token's for one user");
    assert_eq!(up(wide, vec![4; 100]).await.code(), "files_full", "and no more");
}

/// What holds an upload holds one of a short token's, as its token's: the
/// token's places among the uploads coming in, the time an upload may send
/// nothing, and a part's head that never ends.
#[tokio::test]
async fn a_short_tokens_uploads_are_held_as_its_tokens() {
    let env = Env::configured("[files]\nuploads_per_token = 1\nupload_idle_seconds = 1\n");
    let app = env.token("app", APP);
    let short = short_for(&env, &app, "alice", json!({})).await;
    let hanging = {
        let (app_router, short) = (env.app.clone(), short.clone());
        let body = axum::body::Body::from_stream(futures::StreamExt::chain(futures::stream::iter([Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"--b\r\n"))]), futures::stream::pending()));
        tokio::spawn(async move {
            use tower::ServiceExt;
            let request = axum::http::Request::builder().method("POST").uri("/v1/files").header("authorization", format!("Bearer {short}")).header("content-type", "multipart/form-data; boundary=b").body(body).unwrap();
            let response = app_router.oneshot(request).await.unwrap();
            let status = response.status();
            (status, axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap())
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let busy = env.send(&app, "POST", "/v1/files", &[], Some("multipart/form-data; boundary=b"), b"--b--\r\n".to_vec()).await;
    assert_eq!((busy.status, busy.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "uploads_busy"), "the user's upload holds the token's place");
    let (status, body) = hanging.await.unwrap();
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT, "{}", String::from_utf8_lossy(&body));

    // A head that never ends, from a page: ended once the reader holds a little, the rest never taken.
    let taken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut pieces = vec![b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\nX-Long: ".to_vec()];
    pieces.extend((0..256).map(|_| vec![b'a'; 64 << 10]));
    let counted = taken.clone();
    let stream = futures::stream::iter(pieces.into_iter().map(move |piece| {
        counted.fetch_add(piece.len(), std::sync::atomic::Ordering::SeqCst);
        Ok::<_, std::io::Error>(axum::body::Bytes::from(piece))
    }));
    use tower::ServiceExt;
    let request = axum::http::Request::builder().method("POST").uri("/v1/files").header("authorization", format!("Bearer {short}")).header("content-type", "multipart/form-data; boundary=b").body(axum::body::Body::from_stream(stream)).unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(taken.load(std::sync::atomic::Ordering::SeqCst) < 3 << 20, "the server took {} bytes of a 16 MiB head", taken.load(std::sync::atomic::Ordering::SeqCst));
}

/// `GET /v1/files` from a page of `origin`.
async fn from(env: &Env, token: &str, origin: &str) -> Answer {
    env.send(token, "GET", "/v1/files", &[("origin", origin)], None, Vec::new()).await
}

/// A page with a short token is held to the origins the token kept: its own are
/// answered (with the headers a page reads of a file's part), the token's others
/// it narrowed away are refused. A page names no end user: the preflight of one
/// that asks to send `X-AI-End-User` is refused.
#[tokio::test]
async fn a_short_tokens_page_is_held_to_its_origins() {
    use tower::ServiceExt;
    let env = Env::alone();
    let app = env.token("app", APP);
    let narrowed = short_for(&env, &app, "alice", json!({"cors_origins": ["https://a.example"]})).await;
    let inherited = short_for(&env, &app, "bob", json!({})).await;
    let ok = from(&env, &narrowed, "https://a.example").await;
    assert_eq!((ok.status, ok.header("access-control-allow-origin").as_deref()), (StatusCode::OK, Some("https://a.example")));
    let exposed = ok.header("access-control-expose-headers").unwrap();
    assert!(exposed.contains("content-range") && exposed.contains("x-turn-id"), "{exposed}");
    let refused = from(&env, &narrowed, "https://b.example").await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"), "the token's, narrowed away");
    assert_eq!(from(&env, &inherited, "https://b.example").await.status, StatusCode::OK, "not narrowed: the token's");
    assert_eq!(from(&env, &inherited, "https://c.example").await.status, StatusCode::FORBIDDEN);
    let preflight = |headers: &str| {
        let request = axum::http::Request::builder().method("OPTIONS").uri("/v1/files").header("origin", "https://a.example").header("access-control-request-method", "GET").header("access-control-request-headers", headers).body(axum::body::Body::empty()).unwrap();
        env.app.clone().oneshot(request)
    };
    assert_eq!(preflight("authorization").await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(preflight("authorization, x-ai-end-user").await.unwrap().status(), StatusCode::FORBIDDEN, "a page names no end user");
}

/// A token is read from `Authorization` alone: one in the URL is no token.
#[tokio::test]
async fn a_token_is_never_read_from_the_url() {
    let env = Env::alone();
    let app = env.token("app", APP);
    let short = short_for(&env, &app, "alice", json!({})).await;
    for query in ["token", "access_token", "session_token", "authorization"] {
        assert_eq!(env.send_raw("GET", &format!("/v1/files?{query}={short}"), &[]).await.status, StatusCode::UNAUTHORIZED, "{query}");
    }
    assert_eq!(env.send_raw("GET", "/v1/files", &[("cookie", &format!("token={short}"))]).await.status, StatusCode::UNAUTHORIZED);
}

/// A log that writes what the server logs, for the tests that look for what it
/// must not.
#[derive(Clone, Default)]
struct Kept(std::sync::Arc<parking_lot::Mutex<Vec<u8>>>);

impl std::io::Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Nothing of a short token reaches the log: not when one is made, used,
/// refused (the refusal says the address and the kind), or revoked; nor the
/// answer's `Debug`.
#[tokio::test(flavor = "current_thread")]
async fn nothing_of_a_short_token_reaches_the_log() {
    let kept = Kept::default();
    let writer = kept.clone();
    let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || writer.clone()).finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let env = Env::alone();
    let app = env.token("app", APP);
    let made = mint(&env, &app, json!({"end_user": "secret-user-name"})).await.json();
    let (short, id) = (made["token"].as_str().unwrap().to_string(), made["id"].as_str().unwrap().to_string());
    let (signed, tag) = short.rsplit_once('.').unwrap();
    let forged = format!("{signed}.{}", tag.chars().rev().collect::<String>());
    use tower::ServiceExt;
    for presented in [short.as_str(), forged.as_str(), "aics_1.x.y"] {
        let request = axum::http::Request::builder().uri("/v1/files").header("authorization", format!("Bearer {presented}")).extension(axum::extract::ConnectInfo("203.0.113.7:4000".parse::<std::net::SocketAddr>().unwrap())).body(axum::body::Body::empty()).unwrap();
        env.app.clone().oneshot(request).await.unwrap();
    }
    env.send(&app, "DELETE", &format!("/v1/session-tokens/{id}"), &[], None, Vec::new()).await;
    let log = String::from_utf8_lossy(&kept.0.lock()).to_string();
    assert!(log.contains("refused for its token"), "the refusals were logged: {log}");
    for secret in [short.as_str(), signed, tag, &forged, "secret-user-name"] {
        assert!(!log.contains(secret), "the log holds {secret:?}:\n{log}");
    }
    assert!(!log.contains("aics_"), "{log}");
}

/// The types of the short tokens for the SDKs and the screens
/// (`chat/apps/chat-types/src/sessionTokens.generated.ts`), made from what the
/// handlers read and answer.
#[test]
fn the_frontend_types_of_the_short_tokens_are_generated() {
    use ts_rs::TS;
    let cfg = ts_rs::Config::new().with_large_int("number");
    let exported = |declaration: String| match declaration.strip_prefix("type ") {
        Some(rest) => format!("export type {rest}\n\n"),
        None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
    };
    let mut out = String::from(
        "// Made from chat/apps/backend-rs/server/src/session_tokens.rs by the test\n\
         // `the_frontend_types_of_the_short_tokens_are_generated`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-chat-server --lib -- the_frontend_types_of_the_short_tokens` and commit it.\n\n",
    );
    for declaration in [Narrowing::decl(&cfg), Request::decl(&cfg), Response::decl(&cfg), Revoked::decl(&cfg)] {
        out.push_str(&exported(declaration));
    }
    let out = out.trim_end().to_string() + "\n";
    ai_host_contract::testing::settle_generated(&ai_host_contract::testing::chat_types_dir(), "sessionTokens.generated.ts", &out);
}
