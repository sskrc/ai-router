//! What the admin has turned off for a time: a GPU group, a row of the endpoint
//! table, or a bundle (disable-switches-2026-11-25.md). It is kept in
//! `router.db` (`disabled`), not in the rows: a group is only the rows' `group`,
//! and the table is replaced whole when the admin saves it.
//!
//! A row is off when its id or its group is here. What a request does with one
//! is the router's choice of rows (`models::resolve`, `calls::pick_row`, ...): a
//! bundle goes on with its members that are not off, and a row named on its own
//! (or a bundle with none left) is `503 model_disabled`. A call already running
//! is not cut.

use crate::db::Db;
use crate::error::{Error, Result};
use ai_router_core::config::{AiEndpoint, LlmModel};
use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What kind of thing a name of the table `disabled` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A GPU group: every row whose `group` it is.
    Group,
    /// A row of the endpoint table, by id.
    Row,
    /// A bundle, by id.
    Bundle,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Group => "group",
            Kind::Row => "row",
            Kind::Bundle => "bundle",
        }
    }
}

/// What is off now, read once for a request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Disabled {
    pub groups: BTreeSet<String>,
    pub rows: BTreeSet<String>,
    pub bundles: BTreeSet<String>,
}

impl Disabled {
    /// Whether the GPU group `group` is off.
    pub fn group_off(&self, group: &str) -> bool {
        self.groups.contains(group.trim())
    }

    /// Whether a row of the table is off: it, or its group.
    pub fn row_off(&self, row: &AiEndpoint) -> bool {
        row.id.as_deref().is_some_and(|id| self.rows.contains(id)) || self.group_off(&row.group)
    }

    /// [`Self::row_off`] for an LLM row.
    pub fn llm_off(&self, row: &LlmModel) -> bool {
        self.rows.contains(&row.id) || self.group_off(&row.group)
    }

    /// Whether the bundle `id` is off (itself: whether its members are is [`Self::llm_off`]'s).
    pub fn bundle_off(&self, id: &str) -> bool {
        self.bundles.contains(id)
    }

    fn set_of(&mut self, kind: Kind) -> &mut BTreeSet<String> {
        match kind {
            Kind::Group => &mut self.groups,
            Kind::Row => &mut self.rows,
            Kind::Bundle => &mut self.bundles,
        }
    }
}

/// What is off now.
pub fn load(db: &Db) -> Result<Disabled> {
    db.with(|conn| read(conn))
}

fn read(conn: &Connection) -> Result<Disabled> {
    let mut stmt = conn.prepare("SELECT kind, name FROM disabled")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut disabled = Disabled::default();
    for (kind, name) in rows {
        let kind = match kind.as_str() {
            "group" => Kind::Group,
            "row" => Kind::Row,
            "bundle" => Kind::Bundle,
            // Not one this build writes: the file was written by hand.
            _ => continue,
        };
        disabled.set_of(kind).insert(name);
    }
    Ok(disabled)
}

/// The rows of the table as they are written (their ids and groups), for the
/// check that a name to turn off is there.
fn table(conn: &Connection) -> Result<Vec<AiEndpoint>> {
    let mut stmt = conn.prepare("SELECT body FROM endpoints")?;
    let bodies = stmt.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(bodies.iter().filter_map(|body| serde_json::from_str::<AiEndpoint>(body).ok()).collect())
}

/// Turn `name` of `kind` off (`off`) or on again, and say what is off after it.
/// Turning off a name the table (or the bundles) does not have is
/// `Error::NotFound`; turning one on is not, so a name left behind can be
/// cleared.
pub fn set(db: &Db, kind: Kind, name: &str, off: bool) -> Result<Disabled> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("a name to turn off or on is not empty".to_string()));
    }
    db.with(|conn| {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if off {
            let there = match kind {
                Kind::Group => table(&tx)?.iter().any(|row| row.group.trim() == name),
                Kind::Row => tx.query_row("SELECT EXISTS (SELECT 1 FROM endpoints WHERE id = ?1)", [name], |row| row.get(0))?,
                Kind::Bundle => tx.query_row("SELECT EXISTS (SELECT 1 FROM bundles WHERE id = ?1)", [name], |row| row.get(0))?,
            };
            if !there {
                return Err(Error::NotFound(format!("a {} {name:?}", kind.as_str())));
            }
            tx.execute("INSERT OR IGNORE INTO disabled (kind, name) VALUES (?1, ?2)", params![kind.as_str(), name])?;
        } else {
            tx.execute("DELETE FROM disabled WHERE kind = ?1 AND name = ?2", params![kind.as_str(), name])?;
        }
        let disabled = read(&tx)?;
        tx.commit()?;
        Ok(disabled)
    })
}

/// In the transaction that writes the table `rows`: drop the rows and groups
/// it no longer has, so a row or group made again under the name is not born off.
pub(crate) fn keep_rows_of(tx: &Transaction<'_>, rows: &[AiEndpoint]) -> Result<()> {
    let ids: BTreeSet<&str> = rows.iter().filter_map(|row| row.id.as_deref()).collect();
    let groups: BTreeSet<&str> = rows.iter().map(|row| row.group.trim()).collect();
    let now = read(tx)?;
    for (kind, names, kept) in [(Kind::Row, &now.rows, &ids), (Kind::Group, &now.groups, &groups)] {
        for name in names.iter().filter(|name| !kept.contains(name.as_str())) {
            tx.execute("DELETE FROM disabled WHERE kind = ?1 AND name = ?2", params![kind.as_str(), name])?;
        }
    }
    Ok(())
}

/// In the transaction that writes the bundles `ids`: drop the bundles gone.
pub(crate) fn keep_bundles_of(tx: &Transaction<'_>, ids: &[&str]) -> Result<()> {
    for name in read(tx)?.bundles.iter().filter(|name| !ids.contains(&name.as_str())) {
        tx.execute("DELETE FROM disabled WHERE kind = 'bundle' AND name = ?1", [name])?;
    }
    Ok(())
}

/// In the transaction of a row's rename: the row stays off (or on) under its new id.
pub(crate) fn rename_row(tx: &Transaction<'_>, from: &str, to: &str) -> Result<()> {
    tx.execute("DELETE FROM disabled WHERE kind = 'row' AND name = ?1", [to])?;
    tx.execute("UPDATE disabled SET name = ?1 WHERE kind = 'row' AND name = ?2", [to, from])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"[
        {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma4", "id": "gemma"},
        {"service": "ollama", "url": "http://127.0.0.1:11435", "group": "gpu2", "model": "qwen", "id": "qwen"},
        {"service": "yomitoku", "url": "http://127.0.0.1:8601", "group": "gpu1", "id": "ocr"}
    ]"#;

    fn db() -> Db {
        let db = Db::open_in_memory();
        crate::endpoints::replace(&db, &crate::endpoints::parse(TABLE).unwrap()).unwrap();
        crate::bundles::replace(&db, &crate::bundles::parse(r#"[{"id": "both", "members": ["gemma", "qwen"]}]"#, &crate::endpoints::load(&db).unwrap()).unwrap()).unwrap();
        db
    }

    #[test]
    fn a_row_is_off_by_its_id_or_its_group() {
        let db = db();
        let rows = crate::endpoints::load(&db).unwrap();
        set(&db, Kind::Group, "gpu1", true).unwrap();
        let disabled = set(&db, Kind::Bundle, "both", true).unwrap();
        assert_eq!(rows.iter().map(|row| disabled.row_off(row)).collect::<Vec<_>>(), [true, false, true], "the group's rows are off");
        assert!(disabled.bundle_off("both"));
        set(&db, Kind::Group, "gpu1", false).unwrap();
        let disabled = set(&db, Kind::Row, "qwen", true).unwrap();
        assert_eq!(rows.iter().map(|row| disabled.row_off(row)).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(load(&db).unwrap(), disabled, "what is set is what is read");
    }

    #[test]
    fn only_a_name_there_is_turned_off_and_any_is_turned_on() {
        let db = db();
        assert!(matches!(set(&db, Kind::Row, "nobody", true), Err(Error::NotFound(_))));
        assert!(matches!(set(&db, Kind::Group, "gpu9", true), Err(Error::NotFound(_))));
        assert!(matches!(set(&db, Kind::Bundle, "gemma", true), Err(Error::NotFound(_))), "a row's id is no bundle");
        assert!(matches!(set(&db, Kind::Row, " ", true), Err(Error::Invalid(_))));
        assert_eq!(set(&db, Kind::Row, "nobody", false).unwrap(), Disabled::default(), "turning on what is not there is no error");
        set(&db, Kind::Row, "gemma", true).unwrap();
        assert_eq!(set(&db, Kind::Row, "gemma", true).unwrap().rows.len(), 1, "twice is once");
    }

    /// A table or bundles saved without the name drop it; a rename carries it.
    #[test]
    fn what_is_off_follows_the_table_and_the_bundles() {
        let db = db();
        set(&db, Kind::Group, "gpu2", true).unwrap();
        set(&db, Kind::Row, "gemma", true).unwrap();
        set(&db, Kind::Bundle, "both", true).unwrap();
        crate::endpoints::rename(&db, "gemma", "gemma-4").unwrap().unwrap();
        assert!(load(&db).unwrap().rows.contains("gemma-4"), "the row stays off under its new name");
        let without_gpu2: Vec<AiEndpoint> = crate::endpoints::load(&db).unwrap().into_iter().filter(|row| row.group != "gpu2").collect();
        crate::endpoints::replace(&db, &without_gpu2).unwrap();
        let after = load(&db).unwrap();
        assert!(after.groups.is_empty() && after.rows.contains("gemma-4"), "the group the table lost is dropped, the row it kept is not: {after:?}");
        crate::bundles::replace(&db, &[]).unwrap();
        assert!(load(&db).unwrap().bundles.is_empty());
    }
}
