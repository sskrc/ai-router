//! Bundles: LLM rows the admin declares to be the same model, shown to a
//! caller under one name (ai-router-2026-11-01.md section 6). A bundle is
//! `ai_router_core::llm_bundles::ModelBundle`, the type an app's chat uses;
//! which row of it takes a request is `llm_bundles::choose_member`, called by
//! the compatible API (`completion`), and the bundle's abilities are the least
//! of its rows' (`llm_bundles::least`).

use crate::db::Db;
use crate::error::{Error, Result};
use ai_router_core::config::AiEndpoint;
use ai_router_core::llm_bundles::{check_model_bundles, normalize_model_bundles, ModelBundle};

const MAX_NAME_CHARS: usize = 64;
const MAX_BUNDLES: usize = 128;

/// Read bundles as JSON: an array of `{"id": ..., "label": ..., "members":
/// [ids]}` (`label` may be left out), checked against the endpoint table
/// `endpoints`. An id is a name no row has as its id and no other bundle has
/// (a policy lists rows and bundles by one kind of name), and each member is
/// an LLM row with a model (`check_model_bundles`, the check an app's
/// settings make). A member named twice is kept once.
pub fn parse(spec: &str, endpoints: &[AiEndpoint]) -> Result<Vec<ModelBundle>> {
    let bundles: Vec<ModelBundle> = serde_json::from_str(spec)
        .map_err(|error| Error::Invalid(format!("the bundles are not a JSON array of {{id, label, members}}: {error}")))?;
    if bundles.len() > MAX_BUNDLES {
        return Err(Error::Invalid(format!("more than {MAX_BUNDLES} bundles")));
    }
    let bundles = normalize_model_bundles(bundles);
    let mut problems: Vec<String> = Vec::new();
    for bundle in &bundles {
        let id = bundle.id.as_str();
        if id.chars().count() > MAX_NAME_CHARS || id.chars().any(char::is_control) || id == "*" {
            problems.push(format!("{id:?} is not a bundle id"));
        }
    }
    let mut errors = Vec::new();
    check_model_bundles(&bundles, endpoints, &mut errors);
    problems.extend(errors.iter().map(|error| serde_json::to_string(error).unwrap_or_default()));
    if problems.is_empty() {
        Ok(bundles)
    } else {
        Err(Error::Invalid(format!("the bundles are not usable: {}", problems.join("; "))))
    }
}

/// Replace the bundles with `bundles`, in one transaction (a bundle gone is
/// no longer off: `disabled`).
pub fn replace(db: &Db, bundles: &[ModelBundle]) -> Result<()> {
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM bundles", [])?;
        for bundle in bundles {
            let members = serde_json::to_string(&bundle.members).expect("ids are JSON");
            tx.execute("INSERT INTO bundles (id, label, members) VALUES (?1, ?2, ?3)", rusqlite::params![bundle.id, bundle.label, members])?;
        }
        crate::disabled::keep_bundles_of(&tx, &bundles.iter().map(|bundle| bundle.id.as_str()).collect::<Vec<_>>())?;
        tx.commit()?;
        Ok(())
    })
}

/// The members of each bundle that `rows` (a new endpoint table) no longer
/// has, as `(bundle id, missing row ids)`. A bundle names rows by id; one the
/// table lost is left out of the bundle when it is shown, and whoever replaced
/// the table (the CLI, the admin API) tells the admin.
pub fn lost_members(bundles: &[ModelBundle], rows: &[AiEndpoint]) -> Vec<(String, Vec<String>)> {
    bundles
        .iter()
        .filter_map(|bundle| {
            let missing: Vec<String> = bundle.members.iter().filter(|id| !rows.iter().any(|row| row.id.as_deref() == Some(id.as_str()))).cloned().collect();
            (!missing.is_empty()).then(|| (bundle.id.clone(), missing))
        })
        .collect()
}

/// The bundles, by id.
pub fn load(db: &Db) -> Result<Vec<ModelBundle>> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT id, label, members FROM bundles ORDER BY id")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, label, members)| match serde_json::from_str::<Vec<String>>(&members) {
                Ok(members) => Some(ModelBundle { id, label, members }),
                Err(error) => {
                    tracing::warn!(%id, %error, "a bundle of router.db does not read back; it is left out");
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
        let bundles = parse(r#"[{"id": "gemma4", "label": "Gemma", "members": ["local", "cloud"]}, {"id": "a", "members": ["cloud"]}]"#, &table()).unwrap();
        replace(&db, &bundles).unwrap();
        let loaded = load(&db).unwrap();
        assert_eq!(loaded.iter().map(|bundle| bundle.id.as_str()).collect::<Vec<_>>(), ["a", "gemma4"]);
        assert_eq!(loaded[1].members, ["local", "cloud"], "the order the admin gave is kept");
        assert_eq!(loaded[1].label.as_deref(), Some("Gemma"));
        assert_eq!(loaded[0].label, None);
        replace(&db, &parse("[]", &table()).unwrap()).unwrap();
        assert!(load(&db).unwrap().is_empty());
    }

    #[test]
    fn the_members_a_new_table_lost_are_named() {
        let bundles = parse(r#"[{"id": "gemma4", "members": ["local", "cloud"]}, {"id": "a", "members": ["cloud"]}, {"id": "b", "members": ["local"]}]"#, &table()).unwrap();
        let smaller = crate::endpoints::parse(r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#).unwrap();
        assert_eq!(lost_members(&bundles, &smaller), [("gemma4".to_string(), vec!["cloud".to_string()]), ("a".to_string(), vec!["cloud".to_string()])]);
        assert!(lost_members(&bundles, &table()).is_empty());
    }

    #[test]
    fn a_bundle_that_does_not_hold_is_refused() {
        for bad in [
            r#"{"id": "x"}"#,
            r#"[{"id": "x", "members": []}]"#,
            r#"[{"id": "x", "members": ["nobody"]}]"#,
            r#"[{"id": "x", "members": ["ocr"]}]"#,
            r#"[{"id": "local", "members": ["cloud"]}]"#,
            r#"[{"id": "*", "members": ["cloud"]}]"#,
            r#"[{"id": "", "members": ["cloud"]}]"#,
            r#"[{"id": "x", "members": ["cloud"]}, {"id": "x", "members": ["local"]}]"#,
            r#"[{"id": "x", "members": ["cloud"], "other": 1}]"#,
            r#"[{"name": "x", "rows": ["cloud"]}]"#,
        ] {
            assert!(parse(bad, &table()).is_err(), "{bad} was taken");
        }
        let twice = parse(r#"[{"id": "x", "members": ["cloud", "cloud"]}]"#, &table()).unwrap();
        assert_eq!(twice[0].members, ["cloud"], "a member named twice is kept once");
    }
}
