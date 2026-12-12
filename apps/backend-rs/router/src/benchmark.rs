//! The benchmark: how fast each row of the table is, measured by the router
//! itself, row (= model) by row (benchmarks-2026-11-16.md; J4 to J6 of
//! admin-redesign-benchmark-multimodel-2026-11-16.md;
//! benchmark-criteria-2026-11-15.md for the old benchmark this takes up).
//!
//! | Path | |
//! | --- | --- |
//! | `POST /admin/benchmarks` | `{row_ids?}`: starts a run (202 `{run_id}`; 409 `benchmark_running` while one runs; 400 `unknown_row`, `no_rows`) |
//! | `GET /admin/benchmarks` | `{running, progress?, results}`: the latest result of each row |
//! | `DELETE /admin/benchmarks` | `{cancelled}`: stops the run that runs |
//!
//! (The handlers are `admin`'s; this module is what they call.)
//!
//! **Why here and not in `ai-router-core`.** A measurement is a call made the way the
//! outside's are: it takes the row's slot and its model on the GPU group
//! ([`crate::calls::engage_row`], the chat's [`Serving::take_slot`] and
//! [`Serving::take_model`]), reads the liveness round, and borrows the file store's
//! directory for the samples. Those are the router's (`AppState`, `Serving`); the
//! core has the clients only, which the measurements use as the API's handlers do
//! (`LlmClient`, `AiService`, `SpeechEngine`, `MusicEngine`, `Hyperflow`, `Triposr`,
//! `EmbeddingServer`).
//!
//! **What a run is.** One task goes through the rows one at a time (two at once would
//! measure each other), in the table's order. Each row waits for its turn at the lowest
//! class, `batch` ([`CLASS`]): a call of the API that is waiting or running at a more
//! urgent class goes first, and the model another call is using is never taken from it
//! (the arbiter's `use_model` is asked, and waits). The benchmark is no token's call, so it
//! needs no window (`X-AI-Window`, which is how an outside caller is let in at `batch`):
//! it asks for the use the window would have held. A row that cannot get its turn in
//! `Serving::model_wait` fails (`model_busy`) and the run goes on. The run never starts by
//! itself: not at start-up, not when a row is added (the screen offers it).
//!
//! **What is measured** (`measure`): the kind of the row decides. **What is measured by
//! default**: the rows that are not a hosted API (they are billed for each call, and their
//! time is the line's) and not one of the heavy generators; those are measured only when
//! `row_ids` names them ([`select`]).
//!
//! **What is kept** (`store`): the latest result of each row in `router.db` (`benchmarks`),
//! with the row's signature, the service, URL and model it was measured as. A result whose row
//! was deleted or edited (another signature) is dropped when the results are next read
//! ([`report`]); a row measured again replaces its result, a failure included (the screen
//! shows that it failed). A run that is cancelled keeps what it has measured so far, and the
//! row it stopped at and those it had not reached keep their last result, if they had one.

mod grades;
pub(crate) mod measure;
mod samples;
mod store;
#[cfg(test)]
mod tests;

pub use grades::Grade;

use crate::api::AppState;
use crate::error::Result;
use ai_router_core::ai_services::ServiceKind;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::AiEndpoint;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The class a measurement waits in: the lowest, so it yields to any call that is waiting for
/// the same slot or model.
pub const CLASS: LeaseClass = LeaseClass::Batch;

/// The services whose measurement is a generation of a minute or more: measured only when named.
pub const HEAVY_SERVICES: [&str; 8] = ["image-gen", "music-gen", "ace-step", "yue2-turbo", "hyperflow", "triposr", "trellis2", "haru-server"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub key: String,
    pub value: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchError {
    pub code: String,
    pub message: String,
}

/// One row's measurement, as `GET /admin/benchmarks` gives it and the database keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchResult {
    pub row_id: String,
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What the row does, in the names of a token's policy (`llm`, `tts`, `image-gen`, ...).
    pub kind: String,
    pub status: Status,
    /// Said in Japanese, for the screen; the numbers are in `metrics`, the reason a measurement
    /// failed is in `error`.
    pub summary: String,
    pub metrics: Vec<Metric>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    pub took_ms: u64,
    /// Seconds since the epoch.
    pub measured_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<BenchError>,
}

/// How far the run that runs is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub run_id: String,
    pub total: usize,
    pub done: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_row_id: Option<String>,
}

struct Active {
    progress: Progress,
    cancel: CancellationToken,
}

/// How long a row's measurement may take in all ([`measure::LLM_LIMIT`], [`measure::TOTAL_LIMIT`]);
/// a field so that a test can shorten them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub llm: Duration,
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { llm: measure::LLM_LIMIT, total: measure::TOTAL_LIMIT }
    }
}

/// The run that runs, if one does: at most one in the process.
#[derive(Default)]
pub struct Benchmarks {
    active: Mutex<Option<Active>>,
    limits: Limits,
}

impl Benchmarks {
    #[cfg(test)]
    pub fn with_limits(limits: Limits) -> Self {
        Self { active: Mutex::new(None), limits }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub fn progress(&self) -> Option<Progress> {
        self.active.lock().as_ref().map(|active| active.progress.clone())
    }

    /// Stop the run that runs. Whether there was one.
    pub fn cancel(&self) -> bool {
        match self.active.lock().as_ref() {
            Some(active) => {
                active.cancel.cancel();
                true
            }
            None => false,
        }
    }

    fn note(&self, change: impl FnOnce(&mut Progress)) {
        if let Some(active) = self.active.lock().as_mut() {
            change(&mut active.progress);
        }
    }
}

/// What stops a run from starting.
#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    /// A run is running (`409 benchmark_running`).
    Running,
    /// Named rows the table has not (`400 unknown_row`).
    UnknownRows(Vec<String>),
    /// Nothing to measure: the list is empty, or no row of the table is measured by default
    /// (`400 no_rows`).
    NothingToMeasure,
    /// The table or the results could not be read (`500`).
    Store,
}

/// The rows a run measures: those `asked` (in the order asked, each once), else every row that is
/// not a hosted API and not a heavy generator, in the table's order.
pub fn select(rows: &[AiEndpoint], asked: Option<&[String]>) -> std::result::Result<Vec<AiEndpoint>, StartError> {
    let selected: Vec<AiEndpoint> = match asked {
        None => rows.iter().filter(|row| !row.is_hosted_api() && !HEAVY_SERVICES.contains(&row.service.as_str())).cloned().collect(),
        Some(ids) => {
            let unknown: Vec<String> = ids.iter().filter(|id| !rows.iter().any(|row| row.id.as_deref() == Some(id.as_str()))).cloned().collect();
            if !unknown.is_empty() {
                return Err(StartError::UnknownRows(unknown));
            }
            let mut seen: Vec<&str> = Vec::new();
            ids.iter()
                .filter(|id| {
                    let new = !seen.contains(&id.as_str());
                    seen.push(id.as_str());
                    new
                })
                .filter_map(|id| rows.iter().find(|row| row.id.as_deref() == Some(id.as_str())).cloned())
                .collect()
        }
    };
    if selected.is_empty() {
        return Err(StartError::NothingToMeasure);
    }
    Ok(selected)
}

/// What a row was when it was measured: its service, URL and model. The result is the row's only
/// while the row is still this (a key is not part of it, and is never kept here).
pub fn signature(row: &AiEndpoint) -> String {
    format!("{}|{}|{}", row.service.trim(), row.url.trim().trim_end_matches('/'), row.model.as_deref().map(str::trim).unwrap_or_default())
}

/// What a row does, in the names of a policy.
pub fn kind_of(row: &AiEndpoint) -> String {
    ServiceKind::of_service(&row.service).map_or_else(|| row.service.clone(), |kind| kind.as_str().to_string())
}

/// Start a run over `asked` (or the default rows). The run's id.
pub async fn start(state: &AppState, asked: Option<Vec<String>>) -> std::result::Result<String, StartError> {
    let rows = state.db.run(crate::endpoints::load).await.map_err(|error| {
        tracing::error!(%error, "the endpoint table could not be read for a benchmark");
        StartError::Store
    })?;
    let targets = select(&rows, asked.as_deref())?;
    let run_id = format!("bench_{:016x}", rand::random::<u64>());
    let cancel = CancellationToken::new();
    {
        let mut active = state.benchmarks.active.lock();
        if active.is_some() {
            return Err(StartError::Running);
        }
        *active = Some(Active { progress: Progress { run_id: run_id.clone(), total: targets.len(), done: 0, current_row_id: None }, cancel: cancel.clone() });
    }
    tracing::info!(run_id, rows = targets.len(), "a benchmark run starts");
    tokio::spawn(run(state.clone(), run_id.clone(), targets, cancel));
    Ok(run_id)
}

/// Clears the run that runs when the task ends, however it ends.
struct Ends(Arc<Benchmarks>);

impl Drop for Ends {
    fn drop(&mut self) {
        *self.0.active.lock() = None;
    }
}

async fn run(state: AppState, run_id: String, targets: Vec<AiEndpoint>, cancel: CancellationToken) {
    let _ends = Ends(state.benchmarks.clone());
    let mut measured = 0usize;
    for row in &targets {
        if cancel.is_cancelled() {
            break;
        }
        let row_id = row.id.clone().unwrap_or_default();
        state.benchmarks.note(|progress| progress.current_row_id = Some(row_id.clone()));
        let began = std::time::Instant::now();
        let outcome = measure::measure_row(&state, row, &cancel).await;
        let Some(result) = measure::into_result(row, outcome, began.elapsed()) else {
            // Cancelled in the middle of a row: nothing of it is kept.
            break;
        };
        tracing::info!(run_id, row = row_id, status = ?result.status, took_ms = result.took_ms, "a row was measured");
        let signature = signature(row);
        if let Err(error) = state.db.run(move |db| store::save(db, &signature, &result)).await {
            tracing::error!(%error, row = row_id, "a benchmark result could not be kept");
        }
        measured += 1;
        state.benchmarks.note(|progress| progress.done = measured);
    }
    tracing::info!(run_id, measured, cancelled = cancel.is_cancelled(), "a benchmark run ends");
}

/// What `GET /admin/benchmarks` says.
pub struct Report {
    pub running: bool,
    pub progress: Option<Progress>,
    pub results: Vec<BenchResult>,
}

/// The latest result of each row of the table that has one, in the table's order. What belongs to
/// a row that is gone or was edited is deleted here.
pub async fn report(state: &AppState) -> Result<Report> {
    let (running_progress, results) = {
        let progress = state.benchmarks.progress();
        let results = state
            .db
            .run(|db| {
                let rows = crate::endpoints::load(db)?;
                let stored = store::load(db)?;
                let mut keep = Vec::new();
                let mut stale = Vec::new();
                for (stored_signature, result) in stored {
                    match rows.iter().position(|row| row.id.as_deref() == Some(result.row_id.as_str()) && signature(row) == stored_signature) {
                        Some(position) => keep.push((position, result)),
                        None => stale.push(result.row_id),
                    }
                }
                if !stale.is_empty() {
                    store::forget(db, &stale)?;
                }
                keep.sort_by_key(|(position, _)| *position);
                Ok(keep.into_iter().map(|(_, result)| result).collect::<Vec<_>>())
            })
            .await?;
        (progress, results)
    };
    Ok(Report { running: running_progress.is_some(), progress: running_progress, results })
}
