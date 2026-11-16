//! The latest result of each row in `router.db` (`benchmarks`): one row of the table per endpoint
//! row, written when a measurement ends and read, with the signature it was made under, when
//! the results are asked for.

use super::BenchResult;
use crate::db::Db;
use crate::error::{Error, Result};
use rusqlite::params;

/// Keep `result` as the latest of its row, under `signature`.
pub fn save(db: &Db, signature: &str, result: &BenchResult) -> Result<()> {
    let body = serde_json::to_string(result).map_err(|error| Error::Invalid(error.to_string()))?;
    db.with(|conn| {
        conn.execute(
            "INSERT INTO benchmarks (row_id, signature, result, measured_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(row_id) DO UPDATE SET signature = excluded.signature, result = excluded.result, measured_at = excluded.measured_at",
            params![result.row_id, signature, body, result.measured_at],
        )?;
        Ok(())
    })
}

/// Every kept result with its signature. A result that cannot be read (written by another build) is not one.
pub fn load(db: &Db) -> Result<Vec<(String, BenchResult)>> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT signature, result FROM benchmarks ORDER BY measured_at, row_id")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut found = Vec::new();
        for row in rows {
            let (signature, body) = row?;
            if let Ok(result) = serde_json::from_str::<BenchResult>(&body) {
                found.push((signature, result));
            }
        }
        Ok(found)
    })
}

/// Drop the results of `row_ids`.
pub fn forget(db: &Db, row_ids: &[String]) -> Result<()> {
    db.with(|conn| {
        for id in row_ids {
            conn.execute("DELETE FROM benchmarks WHERE row_id = ?1", [id])?;
        }
        Ok(())
    })
}
