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
/// transaction: the server sees the old table or the new one.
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
}
