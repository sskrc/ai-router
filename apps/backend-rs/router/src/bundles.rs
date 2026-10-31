//! Bundles: LLM rows the admin declares to be the same model, shown to a
//! caller under one name (ai-router-2026-11-01.md section 6). Here a bundle is
//! its name and its rows. Choosing among the rows, and the bundle's abilities
//! being the least of its rows', are the compatible API's (step R2).

use crate::db::Db;
use crate::error::{Error, Result};
use rag_core::config::AiEndpoint;
use serde::{Deserialize, Serialize};

const MAX_NAME_CHARS: usize = 64;
const MAX_BUNDLES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub name: String,
    /// Endpoint ids, in the order the admin wants them tried.
    pub rows: Vec<String>,
}

/// Read bundles as JSON: an array of `{"name": ..., "rows": [ids]}`, checked
/// against the endpoint table `endpoints`. A name is a name no row has as its
/// id (a policy lists rows and bundles by one kind of name), each row is an
/// LLM row with a model, and a row is in one bundle at most once.
pub fn parse(spec: &str, endpoints: &[AiEndpoint]) -> Result<Vec<Bundle>> {
    let bundles: Vec<Bundle> = serde_json::from_str(spec).map_err(|error| Error::Invalid(format!("the bundles are not a JSON array of {{name, rows}}: {error}")))?;
    if bundles.len() > MAX_BUNDLES {
        return Err(Error::Invalid(format!("more than {MAX_BUNDLES} bundles")));
    }
    let mut problems: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for bundle in &bundles {
        let name = bundle.name.as_str();
        if name.trim().is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) || name == "*" {
            problems.push(format!("{name:?} is not a bundle name"));
        }
        if seen.contains(&name) {
            problems.push(format!("two bundles are named {name:?}"));
        }
        seen.push(name);
        if endpoints.iter().any(|row| row.id.as_deref() == Some(name)) {
            problems.push(format!("{name:?} is a row's id too: a policy could not say which it means"));
        }
        if bundle.rows.is_empty() {
            problems.push(format!("bundle {name:?} has no rows"));
        }
        for (index, id) in bundle.rows.iter().enumerate() {
            if bundle.rows[..index].contains(id) {
                problems.push(format!("bundle {name:?} has row {id:?} twice"));
            }
            match endpoints.iter().find(|row| row.id.as_deref() == Some(id)) {
                None => problems.push(format!("bundle {name:?}: no row {id:?} in the endpoint table")),
                Some(row) if !row.is_llm() || row.model.is_none() => problems.push(format!("bundle {name:?}: row {id:?} is not an LLM row with a model")),
                Some(_) => {}
            }
        }
    }
    if problems.is_empty() {
        Ok(bundles)
    } else {
        Err(Error::Invalid(format!("the bundles are not usable: {}", problems.join("; "))))
    }
}

/// Replace the bundles with `bundles`, in one transaction.
pub fn replace(db: &Db, bundles: &[Bundle]) -> Result<()> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM bundles", [])?;
        for bundle in bundles {
            let rows = serde_json::to_string(&bundle.rows).expect("ids are JSON");
            tx.execute("INSERT INTO bundles (name, rows) VALUES (?1, ?2)", rusqlite::params![bundle.name, rows])?;
        }
        tx.commit()?;
        Ok(())
    })
}

/// The bundles, by name.
pub fn load(db: &Db) -> Result<Vec<Bundle>> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT name, rows FROM bundles ORDER BY name")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(name, rows)| match serde_json::from_str::<Vec<String>>(&rows) {
                Ok(rows) => Some(Bundle { name, rows }),
                Err(error) => {
                    tracing::warn!(%name, %error, "a bundle of router.db does not read back; it is left out");
                    None
                }
            })
            .collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<AiEndpoint> {
        crate::endpoints::parse(
            r#"[
                {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"},
                {"service": "openai", "url": "https://x.example.com/v1", "model": "gemma4", "id": "cloud", "group": "cloud"},
                {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}
            ]"#,
        )
        .unwrap()
    }

    #[test]
    fn bundles_are_kept_and_read_back_by_name() {
        let db = Db::open_in_memory();
        let bundles = parse(r#"[{"name": "gemma4", "rows": ["local", "cloud"]}, {"name": "a", "rows": ["cloud"]}]"#, &table()).unwrap();
        replace(&db, &bundles).unwrap();
        let loaded = load(&db).unwrap();
        assert_eq!(loaded.iter().map(|bundle| bundle.name.as_str()).collect::<Vec<_>>(), ["a", "gemma4"]);
        assert_eq!(loaded[1].rows, ["local", "cloud"], "the order the admin gave is kept");
        replace(&db, &parse("[]", &table()).unwrap()).unwrap();
        assert!(load(&db).unwrap().is_empty());
    }

    #[test]
    fn a_bundle_that_does_not_hold_is_refused() {
        for bad in [
            r#"{"name": "x"}"#,
            r#"[{"name": "x", "rows": []}]"#,
            r#"[{"name": "x", "rows": ["nobody"]}]"#,
            r#"[{"name": "x", "rows": ["ocr"]}]"#,
            r#"[{"name": "local", "rows": ["cloud"]}]"#,
            r#"[{"name": "*", "rows": ["cloud"]}]"#,
            r#"[{"name": "x", "rows": ["cloud", "cloud"]}]"#,
            r#"[{"name": "x", "rows": ["cloud"]}, {"name": "x", "rows": ["local"]}]"#,
            r#"[{"name": "x", "rows": ["cloud"], "other": 1}]"#,
        ] {
            assert!(parse(bad, &table()).is_err(), "{bad} was taken");
        }
    }
}
