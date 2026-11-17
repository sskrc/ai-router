//! The jobs a token asked for (ai-router-2026-11-01.md section 6): the record
//! of each in `router.db`, and which of them are running now.
//!
//! A job is the router's own thing, not the engine's: the engine's job is what
//! the router follows to make it. The record says how far it is (`state`,
//! `progress`, `stage`), why it failed (a code, never the engine's words), and
//! the files it made (`files`, kept for the token like its uploads). Only the
//! token that asked reads it. The router keeps no job across a restart that
//! it was running: the record says it failed, and the caller asks again
//! ("what the router leaves is the settings, tokens and the file
//! store", section 4).

use crate::db::Db;
use crate::error::Result;
use crate::util::now_ms;
use parking_lot::Mutex;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Separation,
    Upscale,
    Music,
    Cover,
    /// A picture from a prompt (`image-gen`).
    Image,
    /// A video with its sound (`hyperflow`).
    Video,
    /// A 3D mesh from a picture (`triposr`).
    Mesh,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Separation => "separation",
            Kind::Upscale => "upscale",
            Kind::Music => "music",
            Kind::Cover => "cover",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Mesh => "mesh",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "separation" => Kind::Separation,
            "upscale" => Kind::Upscale,
            "music" => Kind::Music,
            "cover" => Kind::Cover,
            "image" => Kind::Image,
            "video" => Kind::Video,
            "mesh" => Kind::Mesh,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    Done,
    Failed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "running" => State::Running,
            "done" => State::Done,
            "failed" => State::Failed,
            _ => State::Queued,
        }
    }
}

/// A file a job made, as the job tells it: read with `GET /v1/files/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub file_id: String,
    pub name: String,
    pub mime_type: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: String,
    pub owner: String,
    pub kind: Kind,
    pub state: State,
    pub progress: Option<f64>,
    pub stage: Option<String>,
    pub error: Option<String>,
    pub outputs: Vec<Output>,
    pub warnings: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub expires_at: i64,
}

impl Record {
    /// What a caller is told of it. Times are seconds.
    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "object": "job",
            "kind": self.kind.as_str(),
            "state": self.state.as_str(),
            "progress": self.progress,
            "stage": self.stage,
            "error": self.error.as_ref().map(|code| json!({"code": code})),
            "outputs": self.outputs,
            "warnings": self.warnings,
            "created_at": self.created_at / 1000,
            "expires_at": self.expires_at / 1000,
        })
    }
}

/// `job_` and 96 random bits: a job's id cannot be guessed.
fn new_id() -> String {
    let mut bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("job_{}", hex::encode(bytes))
}

const COLUMNS: &str = "id, owner, kind, state, progress, stage, error, outputs, warnings, created_at, updated_at, expires_at";

fn record_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let kind: String = row.get(2)?;
    let state: String = row.get(3)?;
    let outputs: String = row.get(7)?;
    let warnings: String = row.get(8)?;
    Ok(Record {
        id: row.get(0)?,
        owner: row.get(1)?,
        kind: Kind::parse(&kind).unwrap_or(Kind::Separation),
        state: State::parse(&state),
        progress: row.get(4)?,
        stage: row.get(5)?,
        error: row.get(6)?,
        outputs: serde_json::from_str(&outputs).unwrap_or_default(),
        warnings: serde_json::from_str(&warnings).unwrap_or_default(),
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        expires_at: row.get(11)?,
    })
}

/// A job asked for: queued, until its engine's turn comes.
pub fn create(db: &Db, owner: &str, kind: Kind, ttl_ms: i64) -> Result<Record> {
    let now = now_ms();
    let record = Record {
        id: new_id(),
        owner: owner.to_string(),
        kind,
        state: State::Queued,
        progress: None,
        stage: Some("queued".to_string()),
        error: None,
        outputs: Vec::new(),
        warnings: Vec::new(),
        created_at: now,
        updated_at: now,
        expires_at: now.saturating_add(ttl_ms),
    };
    db.with(|conn| {
        conn.execute(
            &format!("INSERT INTO jobs ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"),
            params![record.id, record.owner, kind.as_str(), State::Queued.as_str(), record.progress, record.stage, record.error, "[]", "[]", now, now, record.expires_at],
        )?;
        Ok(())
    })?;
    Ok(record)
}

/// The holder's job `id`, if there is one and it has not expired.
pub fn get(db: &Db, owner: &str, id: &str) -> Result<Option<Record>> {
    db.with(|conn| Ok(conn.query_row(&format!("SELECT {COLUMNS} FROM jobs WHERE id = ?1 AND owner = ?2 AND expires_at > ?3"), params![id, owner, now_ms()], record_of).optional()?))
}

/// The holder's jobs, the newest first.
pub fn list(db: &Db, owner: &str, limit: usize) -> Result<Vec<Record>> {
    db.with(|conn| {
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM jobs WHERE owner = ?1 AND expires_at > ?2 ORDER BY created_at DESC, id LIMIT ?3"))?;
        let rows = stmt.query_map(params![owner, now_ms(), limit as i64], record_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// Say how far a running job is. Nothing for a job that is gone (it was
/// deleted, or its time ran out) or already over.
pub fn progress(db: &Db, id: &str, progress: Option<f64>, stage: Option<&str>) {
    let _ = db.with(|conn| {
        conn.execute("UPDATE jobs SET state = 'running', progress = ?2, stage = ?3, updated_at = ?4 WHERE id = ?1 AND state IN ('queued', 'running')", params![id, progress, stage, now_ms()])?;
        Ok(())
    });
}

/// The job done, with the files it made.
pub fn finish_ok(db: &Db, id: &str, outputs: &[Output], warnings: &[String]) {
    let _ = db.with(|conn| {
        conn.execute(
            "UPDATE jobs SET state = 'done', progress = 1.0, stage = NULL, outputs = ?2, warnings = ?3, updated_at = ?4 WHERE id = ?1 AND state IN ('queued', 'running')",
            params![id, serde_json::to_string(outputs).unwrap_or_else(|_| "[]".to_string()), serde_json::to_string(warnings).unwrap_or_else(|_| "[]".to_string()), now_ms()],
        )?;
        Ok(())
    });
}

/// The job failed for `code`.
pub fn finish_failed(db: &Db, id: &str, code: &str) {
    let _ = db.with(|conn| {
        conn.execute("UPDATE jobs SET state = 'failed', stage = NULL, error = ?2, updated_at = ?3 WHERE id = ?1 AND state IN ('queued', 'running')", params![id, code, now_ms()])?;
        Ok(())
    });
}

/// Remove the holder's job. Whether there was one.
pub fn delete(db: &Db, owner: &str, id: &str) -> Result<bool> {
    db.with(|conn| Ok(conn.execute("DELETE FROM jobs WHERE id = ?1 AND owner = ?2", params![id, owner])? > 0))
}

/// What a start finds of a run that was stopped: the jobs it was running did
/// not end, and now say so. How many.
pub fn fail_unfinished(db: &Db) -> Result<usize> {
    db.with(|conn| Ok(conn.execute("UPDATE jobs SET state = 'failed', stage = NULL, error = 'restarted', updated_at = ?1 WHERE state IN ('queued', 'running')", [now_ms()])?))
}

/// What has expired, removed. How many jobs went.
pub fn sweep(db: &Db) -> usize {
    db.with(|conn: &mut Connection| Ok(conn.execute("DELETE FROM jobs WHERE expires_at <= ?1", [now_ms()])?)).unwrap_or(0)
}

/// The jobs running in this process, by id: what stops one (`DELETE`).
#[derive(Default)]
pub struct Jobs {
    running: Mutex<HashMap<String, CancellationToken>>,
}

impl Jobs {
    /// Note a job that is about to run; the token ends it.
    pub fn start(&self, id: &str) -> CancellationToken {
        let cancel = CancellationToken::new();
        self.running.lock().insert(id.to_string(), cancel.clone());
        cancel
    }

    /// The job is over (however it ended).
    pub fn ended(&self, id: &str) {
        self.running.lock().remove(id);
    }

    /// Stop the job `id` if it runs. Whether it did.
    pub fn stop(&self, id: &str) -> bool {
        match self.running.lock().remove(id) {
            Some(cancel) => {
                cancel.cancel();
                true
            }
            None => false,
        }
    }

    #[cfg(test)]
    pub fn running(&self) -> usize {
        self.running.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind has one spelling, the client's `JobKind` and the table's.
    #[test]
    fn every_kind_has_one_spelling() {
        for kind in [Kind::Separation, Kind::Upscale, Kind::Music, Kind::Cover, Kind::Image, Kind::Video, Kind::Mesh] {
            assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(Kind::parse("model"), None);
        let db = Db::open_in_memory();
        for kind in [Kind::Image, Kind::Video, Kind::Mesh] {
            let job = create(&db, "t1", kind, 60_000).unwrap();
            assert_eq!(get(&db, "t1", &job.id).unwrap().unwrap().kind, kind, "read back as written");
            assert_eq!(job.json()["kind"], kind.as_str());
        }
    }

    #[test]
    fn a_job_is_the_holders_alone_and_is_followed_to_its_end() {
        let db = Db::open_in_memory();
        let job = create(&db, "t1", Kind::Separation, 60_000).unwrap();
        assert!(job.id.starts_with("job_") && job.id.len() == 28);
        assert_ne!(create(&db, "t1", Kind::Music, 60_000).unwrap().id, job.id, "ids are not a counter");
        assert_eq!(get(&db, "t1", &job.id).unwrap().unwrap().state, State::Queued);
        assert!(get(&db, "t2", &job.id).unwrap().is_none(), "another holder's job is not there");
        assert!(list(&db, "t2", 10).unwrap().is_empty());
        assert!(!delete(&db, "t2", &job.id).unwrap());

        progress(&db, &job.id, Some(0.4), Some("separating"));
        let running = get(&db, "t1", &job.id).unwrap().unwrap();
        assert_eq!((running.state, running.progress, running.stage.as_deref()), (State::Running, Some(0.4), Some("separating")));
        let output = Output { file_id: "file_1".into(), name: "vocals.wav".into(), mime_type: "audio/wav".into(), bytes: 10 };
        finish_ok(&db, &job.id, std::slice::from_ref(&output), &["truncated".to_string()]);
        let done = get(&db, "t1", &job.id).unwrap().unwrap();
        assert_eq!((done.state, done.progress, done.outputs.clone(), done.warnings.clone()), (State::Done, Some(1.0), vec![output], vec!["truncated".to_string()]));
        // A job that is over is not moved by what comes late.
        finish_failed(&db, &job.id, "late");
        progress(&db, &job.id, Some(0.1), Some("late"));
        assert_eq!(get(&db, "t1", &job.id).unwrap().unwrap().state, State::Done);
        let shown = done.json();
        assert_eq!((shown["object"].as_str(), shown["kind"].as_str(), shown["state"].as_str(), shown["error"].is_null()), (Some("job"), Some("separation"), Some("done"), true));
        assert!(delete(&db, "t1", &job.id).unwrap());
        assert!(get(&db, "t1", &job.id).unwrap().is_none());
    }

    #[test]
    fn a_failed_job_says_a_code_and_an_unfinished_one_fails_when_the_router_starts() {
        let db = Db::open_in_memory();
        let failed = create(&db, "t1", Kind::Music, 60_000).unwrap();
        finish_failed(&db, &failed.id, "engine_failed");
        let shown = get(&db, "t1", &failed.id).unwrap().unwrap().json();
        assert_eq!((shown["state"].as_str(), shown["error"]["code"].as_str()), (Some("failed"), Some("engine_failed")));
        let running = create(&db, "t1", Kind::Separation, 60_000).unwrap();
        progress(&db, &running.id, None, Some("separating"));
        let queued = create(&db, "t1", Kind::Separation, 60_000).unwrap();
        let done = create(&db, "t1", Kind::Separation, 60_000).unwrap();
        finish_ok(&db, &done.id, &[], &[]);
        assert_eq!(fail_unfinished(&db).unwrap(), 2);
        for id in [&running.id, &queued.id] {
            let record = get(&db, "t1", id).unwrap().unwrap();
            assert_eq!((record.state, record.error.as_deref()), (State::Failed, Some("restarted")));
        }
        assert_eq!(get(&db, "t1", &done.id).unwrap().unwrap().state, State::Done);
        assert_eq!(get(&db, "t1", &failed.id).unwrap().unwrap().error.as_deref(), Some("engine_failed"), "a failure keeps its own code");
    }

    #[test]
    fn a_job_expires_and_is_swept() {
        let db = Db::open_in_memory();
        let job = create(&db, "t1", Kind::Cover, -1).unwrap();
        assert!(get(&db, "t1", &job.id).unwrap().is_none());
        assert!(list(&db, "t1", 10).unwrap().is_empty());
        assert_eq!(sweep(&db), 1);
        let kept = create(&db, "t1", Kind::Cover, 60_000).unwrap();
        assert_eq!(sweep(&db), 0);
        assert!(get(&db, "t1", &kept.id).unwrap().is_some());
    }

    #[test]
    fn a_running_job_is_stopped_once() {
        let jobs = Jobs::default();
        let cancel = jobs.start("job_1");
        assert!(!cancel.is_cancelled());
        assert!(jobs.stop("job_1") && cancel.is_cancelled());
        assert!(!jobs.stop("job_1"), "nothing to stop twice");
        let other = jobs.start("job_2");
        jobs.ended("job_2");
        assert!(!jobs.stop("job_2") && !other.is_cancelled(), "a job that ended is not stopped");
    }
}
