//! The endpoint table: `ai_router_core::config::AiEndpoint` rows, the very shape
//! a calling app keeps in its `AI_ENDPOINTS` setting, so an admin moves a table
//! across by importing it.

use crate::db::Db;
use crate::error::{Error, Result};
use ai_router_core::config::{check_ai_endpoints, normalize_ai_endpoints, AiEndpoint};
use std::collections::BTreeMap;

/// The longest endpoint table the router takes: far above what a deployment
/// has, below what would make a typo in the file a long list.
const MAX_ROWS: usize = 512;

/// What an import did: how many rows of each service are in the table now.
#[derive(Debug, PartialEq, Eq)]
pub struct Imported {
    pub rows: usize,
    pub per_service: BTreeMap<String, usize>,
}

/// Read a table as JSON (an array of rows) strictly: a row that is not a row,
/// a service this build does not know, a URL missing or an id used twice is an
/// error that names the row, and nothing is kept. (a calling app's own reader drops
/// such rows and says so; an import is the admin's one chance to see it.)
pub fn parse(spec: &str) -> Result<Vec<AiEndpoint>> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(spec).map_err(|error| Error::Invalid(format!("the endpoint table is not a JSON array of rows: {error}")))?;
    if rows.is_empty() {
        return Err(Error::Invalid("the endpoint table has no rows (an import replaces the table; to empty it, delete the database)".to_string()));
    }
    if rows.len() > MAX_ROWS {
        return Err(Error::Invalid(format!("the endpoint table has more than {MAX_ROWS} rows")));
    }
    let mut parsed = Vec::with_capacity(rows.len());
    let mut problems: Vec<String> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        match serde_json::from_value::<AiEndpoint>(row) {
            Ok(row) => parsed.push(row),
            Err(error) => problems.push(format!("row {index}: {error}")),
        }
    }
    if !problems.is_empty() {
        return Err(Error::Invalid(problems.join("; ")));
    }
    let rows = normalize_ai_endpoints(parsed);
    let mut errors = Vec::new();
    check_ai_endpoints(&rows, &mut errors);
    if !errors.is_empty() {
        let said = errors.iter().map(|error| serde_json::to_string(error).unwrap_or_default()).collect::<Vec<_>>();
        return Err(Error::Invalid(format!("the endpoint table is not usable: {}", said.join("; "))));
    }
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let id = row.id.as_deref().unwrap_or_default();
        if let Some(first) = seen.insert(id, index) {
            return Err(Error::Invalid(format!("rows {first} and {index} have the same id {id:?}")));
        }
    }
    Ok(rows)
}

/// Replace the table with `rows` (already read by [`parse`]), in one
/// transaction: the server sees the old table or the new one. A row or group
/// it no longer has is no longer off (`disabled`).
pub fn replace(db: &Db, rows: &[AiEndpoint]) -> Result<Imported> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM endpoints", [])?;
        let mut per_service: BTreeMap<String, usize> = BTreeMap::new();
        for (position, row) in rows.iter().enumerate() {
            let body = serde_json::to_string(row).expect("a row is JSON");
            tx.execute(
                "INSERT INTO endpoints (position, id, service, url, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![position as i64, row.id.as_deref().unwrap_or_default(), row.service, row.url, body],
            )?;
            *per_service.entry(row.service.clone()).or_default() += 1;
        }
        crate::disabled::keep_rows_of(&tx, rows)?;
        tx.commit()?;
        Ok(Imported { rows: rows.len(), per_service })
    })
}

/// The table, in the order it was written. A row that does not read back
/// (the file was written by hand) is left out, and said.
pub fn load(db: &Db) -> Result<Vec<AiEndpoint>> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT id, body FROM endpoints ORDER BY position")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, body)| match serde_json::from_str::<AiEndpoint>(&body) {
                Ok(row) => Some(row),
                Err(error) => {
                    tracing::warn!(%id, %error, "an endpoint row of router.db does not read back; it is left out");
                    None
                }
            })
            .collect())
    })
}

/// The longest name a row can be renamed to.
pub const MAX_ID_CHARS: usize = 64;

/// Whether `id` can be a row's name in the API: 1 to 64 of `[A-Za-z0-9._:-]`.
/// A `/` would not fit in `GET /v1/models/{id}`, a space not in a caller's
/// setting (readable-row-ids-2026-11-24.md).
pub fn is_usable_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= MAX_ID_CHARS && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | ':' | '-'))
}

/// Why a rename was not made.
#[derive(Debug, PartialEq, Eq)]
pub enum RenameRefusal {
    /// The new name is not a usable id ([`is_usable_id`]).
    InvalidId,
    /// No row has the old name.
    NotFound,
    /// Another row, or a bundle, has the new name.
    Taken,
}

/// Give the row `from` the id `to`, and everything that names it by id with
/// it, in one transaction: the row (its column and its body), the bundles'
/// `members`, the tokens' `models` (revoked ones too, so a policy shown later
/// still names the row), whether it is off (`disabled`) and the row's benchmark result. What only memory holds
/// of the row (liveness, what its server said, the slots) is keyed again by
/// the next round. The table after it, or why it was not made.
pub fn rename(db: &Db, from: &str, to: &str) -> Result<std::result::Result<Vec<AiEndpoint>, RenameRefusal>> {
    if !is_usable_id(to) {
        return Ok(Err(RenameRefusal::InvalidId));
    }
    let renamed = db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let body: Option<String> = rusqlite::OptionalExtension::optional(tx.query_row("SELECT body FROM endpoints WHERE id = ?1", [from], |row| row.get(0)))?;
        let Some(body) = body else {
            return Ok(Err(RenameRefusal::NotFound));
        };
        if from == to {
            return Ok(Ok(()));
        }
        let taken: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM endpoints WHERE id = ?1) OR EXISTS (SELECT 1 FROM bundles WHERE id = ?1)",
            [to],
            |row| row.get(0),
        )?;
        if taken {
            return Ok(Err(RenameRefusal::Taken));
        }
        let mut row: AiEndpoint = serde_json::from_str(&body).map_err(|error| Error::Invalid(format!("the row {from:?} does not read back: {error}")))?;
        row.id = Some(to.to_string());
        tx.execute("UPDATE endpoints SET id = ?1, body = ?2 WHERE id = ?3", rusqlite::params![to, serde_json::to_string(&row).expect("a row is JSON"), from])?;
        rename_in_json_lists(&tx, "SELECT id, members FROM bundles", "UPDATE bundles SET members = ?1 WHERE id = ?2", None, from, to)?;
        rename_in_json_lists(&tx, "SELECT id, policy FROM tokens", "UPDATE tokens SET policy = ?1 WHERE id = ?2", Some("models"), from, to)?;
        crate::disabled::rename_row(&tx, from, to)?;
        // A result kept under the new name is of a row that is gone (or of this one, from before an undo).
        tx.execute("DELETE FROM benchmarks WHERE row_id = ?1", [to])?;
        let result: Option<String> = rusqlite::OptionalExtension::optional(tx.query_row("SELECT result FROM benchmarks WHERE row_id = ?1", [from], |row| row.get(0)))?;
        if let Some(result) = result {
            let mut result: serde_json::Value = serde_json::from_str(&result).unwrap_or(serde_json::Value::Null);
            if let Some(object) = result.as_object_mut() {
                object.insert("row_id".to_string(), serde_json::Value::String(to.to_string()));
                tx.execute("UPDATE benchmarks SET row_id = ?1, result = ?2 WHERE row_id = ?3", rusqlite::params![to, result.to_string(), from])?;
            } else {
                tx.execute("DELETE FROM benchmarks WHERE row_id = ?1", [from])?;
            }
        }
        tx.commit()?;
        Ok(Ok(()))
    })?;
    match renamed {
        Ok(()) => Ok(Ok(load(db)?)),
        Err(refusal) => Ok(Err(refusal)),
    }
}

/// In each row `select` reads (`id`, JSON), the strings `from` of the list (the
/// JSON itself, or its field `field`) become `to`, and the rows that changed are
/// written back with `update` (`?1` the JSON, `?2` the id).
fn rename_in_json_lists(tx: &rusqlite::Transaction<'_>, select: &str, update: &str, field: Option<&str>, from: &str, to: &str) -> Result<()> {
    let found: Vec<(String, String)> = {
        let mut stmt = tx.prepare(select)?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, text) in found {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let list = match field {
            Some(field) => value.get_mut(field),
            None => Some(&mut value),
        };
        let Some(serde_json::Value::Array(items)) = list else { continue };
        let mut changed = false;
        for item in items.iter_mut() {
            if item.as_str() == Some(from) {
                *item = serde_json::Value::String(to.to_string());
                changed = true;
            }
        }
        if changed {
            tx.execute(update, rusqlite::params![value.to_string(), id])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"[
        {"service": "ollama", "url": "http://127.0.0.1:11434/", "group": "gpu1", "model": "gemma4:e4b", "id": "gemma", "api_key": "secret-key"},
        {"service": "yomitoku", "url": "http://127.0.0.1:8601", "group": "gpu1"},
        {"service": "openai", "url": "https://api.openai.com/v1", "model": "gpt-x", "group": "cloud"}
    ]"#;

    #[test]
    fn an_import_replaces_the_table_and_reads_back_in_order() {
        let db = Db::open_in_memory();
        let rows = parse(TABLE).unwrap();
        let imported = replace(&db, &rows).unwrap();
        assert_eq!(imported.rows, 3);
        assert_eq!(imported.per_service.get("ollama"), Some(&1));
        let loaded = load(&db).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].id.as_deref(), Some("gemma"));
        assert_eq!(loaded[0].url, "http://127.0.0.1:11434", "the table is normalised as a calling app reads it");
        assert_eq!(loaded[0].api_key.as_deref(), Some("secret-key"), "the row's key is kept: the router calls the row with it");
        assert_eq!(loaded[1].service, "yomitoku");
        assert!(loaded[2].id.is_some(), "a row without an id gets the derived one");
        replace(&db, &parse(r#"[{"service": "face", "url": "http://127.0.0.1:8602", "group": "gpu1"}]"#).unwrap()).unwrap();
        assert_eq!(load(&db).unwrap().len(), 1, "a second import is the table, not an addition");
    }

    #[test]
    fn a_table_with_a_bad_row_is_refused_whole() {
        let db = Db::open_in_memory();
        replace(&db, &parse(TABLE).unwrap()).unwrap();
        for bad in [
            "not json",
            "[]",
            r#"[{"service": "weather", "url": "http://x", "group": "gpu1"}]"#,
            r#"[{"service": "ollama", "group": "gpu1"}]"#,
            r#"[{"service": "ollama", "url": "", "group": "gpu1"}]"#,
            r#"[{"service": "ollama", "url": "http://a", "model": 3, "group": "gpu1"}]"#,
            r#"[{"service": "ollama", "url": "http://a", "id": "x", "group": "gpu1"}, {"service": "face", "url": "http://b", "id": "x", "group": "gpu1"}]"#,
        ] {
            assert!(parse(bad).is_err(), "{bad} was taken");
        }
        assert_eq!(load(&db).unwrap().len(), 3, "a refused import changes nothing");
    }

    /// A rename moves the row's id and every name of it that is kept: the
    /// bundles, the tokens' policies, the benchmark result. The key stays.
    #[test]
    fn a_rename_moves_the_row_and_what_names_it() {
        let db = Db::open_in_memory();
        replace(&db, &parse(TABLE).unwrap()).unwrap();
        crate::bundles::replace(&db, &[ai_router_core::llm_bundles::ModelBundle { id: "set".into(), label: None, members: vec!["gemma".into()] }]).unwrap();
        let (named, _) = crate::tokens::create(&db, "app", crate::policy::Policy::parse(r#"{"models": ["gemma", "other"], "services": ["llm"]}"#).unwrap()).unwrap();
        let (all, _) = crate::tokens::create(&db, "wide", crate::policy::Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap()).unwrap();
        db.with(|conn| {
            conn.execute("INSERT INTO benchmarks (row_id, signature, result, measured_at) VALUES ('gemma', 's', '{\"row_id\": \"gemma\", \"x\": 1}', 1)", [])?;
            Ok(())
        })
        .unwrap();

        let rows = rename(&db, "gemma", "gemma4:e4b").unwrap().unwrap();
        assert_eq!(rows[0].id.as_deref(), Some("gemma4:e4b"));
        assert_eq!(rows[0].api_key.as_deref(), Some("secret-key"), "the key stays with the row");
        assert_eq!(load(&db).unwrap()[0].id.as_deref(), Some("gemma4:e4b"));
        assert_eq!(crate::bundles::load(&db).unwrap()[0].members, ["gemma4:e4b"]);
        let tokens = crate::tokens::list(&db).unwrap();
        assert_eq!(tokens.iter().find(|token| token.id == named.id).unwrap().policy.models, ["gemma4:e4b", "other"]);
        assert_eq!(tokens.iter().find(|token| token.id == all.id).unwrap().policy.models, ["*"]);
        let (row_id, result): (String, String) = db.with(|conn| Ok(conn.query_row("SELECT row_id, result FROM benchmarks", [], |row| Ok((row.get(0)?, row.get(1)?)))?)).unwrap();
        assert_eq!(row_id, "gemma4:e4b");
        assert!(result.contains("\"row_id\":\"gemma4:e4b\""), "{result}");

        db.with(|conn| {
            conn.execute("INSERT INTO benchmarks (row_id, signature, result, measured_at) VALUES ('back', 's', '{\"row_id\": \"back\"}', 2)", [])?;
            Ok(())
        })
        .unwrap();
        rename(&db, "gemma4:e4b", "back").unwrap().unwrap();
        let kept: Vec<String> = db.with(|conn| Ok(conn.prepare("SELECT row_id FROM benchmarks")?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)).unwrap();
        assert_eq!(kept, ["back"], "a result left under the new name gives way to the row's own");
        rename(&db, "back", "gemma4:e4b").unwrap().unwrap();

        assert_eq!(rename(&db, "gemma4:e4b", "gemma4:e4b").unwrap().unwrap().len(), 3, "the same name is no change");
        assert_eq!(rename(&db, "gemma", "x").unwrap().unwrap_err(), RenameRefusal::NotFound);
        let other = load(&db).unwrap()[1].id.clone().unwrap();
        assert_eq!(rename(&db, "gemma4:e4b", &other).unwrap().unwrap_err(), RenameRefusal::Taken);
        assert_eq!(rename(&db, "gemma4:e4b", "set").unwrap().unwrap_err(), RenameRefusal::Taken, "a bundle's name is taken too");
        for bad in ["", "a/b", "a b", "名前", &"x".repeat(MAX_ID_CHARS + 1)] {
            assert_eq!(rename(&db, "gemma4:e4b", bad).unwrap().unwrap_err(), RenameRefusal::InvalidId, "{bad:?}");
        }
        assert_eq!(load(&db).unwrap()[0].id.as_deref(), Some("gemma4:e4b"), "a refused rename changes nothing");
    }
}
