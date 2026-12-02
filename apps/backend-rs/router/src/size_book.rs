//! What the arbiter saw each model take, kept across a restart
//! (embedding-not-resident-e7-2026-11-15.md).
//!
//! The arbiter loads two models together only when it knows what both take,
//! and it learns what a model takes while it is loaded (`vram`). After a restart
//! it knows nothing, so the first use of the embedding model beside a chat
//! model that is in use waited for the chat to end. The router restarts at every
//! setup. This file is what the last run saw, read back as an *estimate* for the
//! models no server has said the size of yet ([`GpuGroups::seed_size`]).
//!
//! It is a file of its own (`<data_dir>/model-sizes.json`) and not a table of
//! `router.db`, on purpose: it is a cache, which can be lost or wrong without
//! harm, while `router.db` is the operator's (tokens, rows, keys) and stops the
//! router when its schema differs. A file that cannot be read is not used and is
//! made again. Nothing carries an older form of it across a change of this one.
//!
//! What is kept of a size, and why it is not believed too much:
//!
//! - Each record has the time it was seen and the identity of the model it
//!   was seen of: the server's URL and the model the server named (an AI
//!   service says the file it loaded in its status). An estimate whose identity the
//!   server now contradicts (another model file, another machine) is taken back
//!   at once, and the arbiter judges the model as unknown, as before this file.
//! - A size a server says replaces the estimate, and is never replaced by one.
//! - A record is read back only when its size is between [`MIN_BYTES`] and
//!   [`MAX_BYTES`] and it is not older than [`KEEP`]; a record that is not,
//!   or a file that is not of this version, is left out (and dropped from the
//!   file at the next write).
//! - The file is written when a record changes (a size, an identity, or the day
//!   the time was last renewed), never at every round; a failed write is a
//!   warning and the next round tries again.

use ai_router_core::arbiter::gpu::GpuGroups;
use ai_router_core::arbiter::models::ModelKey;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The file, in the data directory.
pub const FILE: &str = "model-sizes.json";
/// The form of the file: another is not read.
const VERSION: u32 = 1;
/// The least a model takes of a device that is believed (1 MiB): below it the
/// value is a mistake, and an estimate of 0 would let anything in.
pub const MIN_BYTES: u64 = 1 << 20;
/// The most (1 TiB): above it the value is a mistake.
pub const MAX_BYTES: u64 = 1 << 40;
/// How long a model that is not seen again is remembered.
pub const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);
/// A size seen again is written again at most this often, to renew its time.
const RENEW: Duration = Duration::from_secs(24 * 3600);

/// One model's size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    group: String,
    service: String,
    model: String,
    size: u64,
    /// The URL of the server and the model it named (`identity`).
    identity: String,
    /// When it was seen (or last renewed): milliseconds since the epoch.
    seen_at: i64,
}

impl Record {
    fn key(&self) -> ModelKey {
        ModelKey::new(&self.group, &self.service, &self.model)
    }

    fn usable(&self, now_ms: i64) -> bool {
        (MIN_BYTES..=MAX_BYTES).contains(&self.size) && !expired(self.seen_at, now_ms) && self.seen_at <= now_ms.saturating_add(RENEW.as_millis() as i64)
    }
}

fn expired(seen_at: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(seen_at) > KEEP.as_millis() as i64
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    /// Each record apart: one that does not read is left out, not the file.
    models: Vec<serde_json::Value>,
}

/// What a round learnt of the servers' identities ([`identity`]).
#[derive(Debug, Default)]
pub struct Seen {
    /// The identity of a model whose size a server said in this round.
    pub observed: HashMap<ModelKey, String>,
    /// The identity of a model whose server answered, loaded or not.
    pub stated: HashMap<ModelKey, String>,
}

/// What names a model beyond its key: where its server is, and the model it
/// says it has (an AI service's `model`, an Ollama's name).
pub fn identity(url: &str, model: &str) -> String {
    format!("{}|{}", url.trim_end_matches('/'), model)
}

/// The sizes of the last runs, as they are on disk and in memory.
pub struct SizeBook {
    path: PathBuf,
    records: HashMap<ModelKey, Record>,
    /// The file differs from the records.
    dirty: bool,
    /// The last write failed (so that it is said once, not every round).
    failing: bool,
}

impl SizeBook {
    /// Reads `<dir>/model-sizes.json`: never fails. What cannot be read is
    /// not used (and is said); the file is made again at the next write.
    pub fn open(dir: &Path, now_ms: i64) -> Self {
        let path = dir.join(FILE);
        let mut book = Self { path, records: HashMap::new(), dirty: false, failing: false };
        let text = match std::fs::read_to_string(&book.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return book,
            Err(error) => {
                tracing::warn!(%error, path = %book.path.display(), "the file of the models' sizes cannot be read: not used");
                book.dirty = true;
                return book;
            }
        };
        let file: File = match serde_json::from_str(&text) {
            Ok(file) => file,
            Err(error) => {
                tracing::warn!(%error, path = %book.path.display(), "the file of the models' sizes is not readable: not used");
                book.dirty = true;
                return book;
            }
        };
        if file.version != VERSION {
            tracing::warn!(version = file.version, path = %book.path.display(), "the file of the models' sizes is of another version: not used");
            book.dirty = true;
            return book;
        }
        let total = file.models.len();
        for value in file.models {
            if let Some(record) = serde_json::from_value::<Record>(value).ok().filter(|record| record.usable(now_ms)) {
                book.records.insert(record.key(), record);
            }
        }
        if book.records.len() != total {
            tracing::info!(left_out = total - book.records.len(), "records of the models' sizes that were out of range or old were left out");
            book.dirty = true;
        }
        book
    }

    /// Gives the arbiter what was read as estimates. How many were taken.
    pub fn seed(&self, gpu: &GpuGroups) -> usize {
        self.records.iter().filter(|(key, record)| gpu.seed_size(key, record.size)).count()
    }

    /// Follows the arbiter after a round of questions: takes back the estimates
    /// the servers contradict, records the sizes that were seen, and forgets what
    /// is gone (`table`: the models of the rows now; empty when it could not be
    /// said). Whether the file now differs from the records.
    pub fn follow(&mut self, gpu: &GpuGroups, seen: &Seen, table: &HashSet<ModelKey>, now_ms: i64) -> bool {
        // An estimate of a model whose server now names another one is not of it.
        for (key, now) in &seen.stated {
            if self.records.get(key).is_some_and(|record| record.identity != *now) && gpu.drop_estimate(key) {
                tracing::info!(group = %key.group, service = %key.service, model = %key.model, "the model is not the one whose size was kept: the estimate is taken back");
                self.records.remove(key);
                self.dirty = true;
            }
        }
        let sizes = gpu.seen_sizes();
        for (key, size) in &sizes {
            if !(MIN_BYTES..=MAX_BYTES).contains(size) {
                continue;
            }
            let observed = seen.observed.get(key);
            let fresh = match self.records.get(key) {
                Some(record) if record.size == *size && observed.is_none_or(|identity| *identity == record.identity) => {
                    // The same: only its time is renewed, once a day.
                    observed.is_some() && now_ms.saturating_sub(record.seen_at) >= RENEW.as_millis() as i64
                }
                _ => true,
            };
            if fresh {
                let identity = observed.or_else(|| seen.stated.get(key)).cloned().unwrap_or_default();
                self.records.insert(key.clone(), Record { group: key.group.clone(), service: key.service.clone(), model: key.model.clone(), size: *size, identity, seen_at: now_ms });
                self.dirty = true;
            }
        }
        // A record not confirmed in this run goes when it is old, or its row is
        // gone from a table that could be read.
        let confirmed: HashSet<&ModelKey> = sizes.iter().map(|(key, _)| key).collect();
        let before = self.records.len();
        self.records.retain(|key, record| confirmed.contains(key) || !(expired(record.seen_at, now_ms) || (!table.is_empty() && !table.contains(key))));
        if self.records.len() != before {
            self.dirty = true;
        }
        self.dirty
    }

    /// What to write, when the file differs from the records.
    pub fn pending(&self) -> Option<Write> {
        if !self.dirty {
            return None;
        }
        let mut sorted: Vec<&Record> = self.records.values().collect();
        sorted.sort_by(|a, b| (&a.group, &a.service, &a.model).cmp(&(&b.group, &b.service, &b.model)));
        let file = File { version: VERSION, models: sorted.into_iter().filter_map(|record| serde_json::to_value(record).ok()).collect() };
        let bytes = serde_json::to_vec_pretty(&file).ok()?;
        Some(Write { path: self.path.clone(), bytes })
    }

    /// Tells the book how the write of [`Self::pending`] went. A failure is a
    /// warning once; the records stay different from the file, so the next
    /// round writes again.
    pub fn written(&mut self, result: std::io::Result<()>) {
        match result {
            Ok(()) => {
                self.dirty = false;
                if self.failing {
                    tracing::info!(path = %self.path.display(), "the file of the models' sizes is written again");
                }
                self.failing = false;
            }
            Err(error) => {
                if !self.failing {
                    tracing::warn!(%error, path = %self.path.display(), "the file of the models' sizes cannot be written: what was seen is not kept across a restart (tried again every round)");
                }
                self.failing = true;
            }
        }
    }

    #[cfg(test)]
    fn sizes(&self) -> HashMap<ModelKey, u64> {
        self.records.iter().map(|(key, record)| (key.clone(), record.size)).collect()
    }
}

/// A file to write: whole, to a name of its own, and moved over the old one,
/// so a stop in the middle leaves the old file.
pub struct Write {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Write {
    /// Blocking: call it off the runtime.
    pub fn run(self) -> std::io::Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt;
        let temporary = self.path.with_extension("json.tmp");
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temporary)?;
        file.write_all(&self.bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, &self.path).inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
    }
}

/// Milliseconds since the epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_router_core::arbiter::gpu::LeaseClass;
    use ai_router_core::arbiter::models::Evictor;
    use std::sync::Arc;

    const GB: u64 = 1 << 30;
    const NOW: i64 = 1_800_000_000_000;
    const DAY: i64 = 24 * 3600 * 1000;

    fn chat() -> ModelKey {
        ModelKey::new("gpu1", "ollama", "gemma4")
    }

    fn embedding() -> ModelKey {
        ModelKey::new("gpu1", "embedding", "")
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            Self(crate::db::test_dir())
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct NoEvictions;

    #[async_trait::async_trait]
    impl Evictor for NoEvictions {
        async fn evict(&self, _key: &ModelKey) -> bool {
            true
        }
    }

    /// A new arbiter, as a restart makes: a 12 GB device with 512 MB kept.
    fn arbiter() -> Arc<GpuGroups> {
        let gpu = Arc::new(GpuGroups::default());
        gpu.set_evictor(Arc::new(NoEvictions));
        gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
        gpu
    }

    fn table() -> HashSet<ModelKey> {
        HashSet::from([chat(), embedding()])
    }

    fn said(key: &ModelKey, identity: &str) -> Seen {
        let mut seen = Seen::default();
        seen.observed.insert(key.clone(), identity.to_string());
        seen.stated.insert(key.clone(), identity.to_string());
        seen
    }

    fn write(book: &mut SizeBook) {
        let job = book.pending().expect("something to write");
        book.written(job.run());
    }

    /// The run before saw both sizes and wrote them; a new arbiter at the same
    /// place reads them back, and the embedding model is loaded beside a chat
    /// model in use without waiting, which it did not do before the file.
    #[tokio::test(start_paused = true)]
    async fn a_size_seen_before_a_restart_lets_the_embedding_model_in_beside_a_busy_chat() {
        let dir = Dir::new();
        let before = arbiter();
        before.observe_size(&chat(), 6 * GB);
        before.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        let mut seen = said(&chat(), "http://127.0.0.1:11434|gemma4");
        seen.observed.extend(said(&embedding(), "http://127.0.0.1:8601|bge-m3.gguf").observed);
        assert!(book.follow(&before, &seen, &table(), NOW));
        write(&mut book);

        // The restart: nothing is known but the file.
        let without = arbiter();
        without.observe_size(&chat(), 6 * GB);
        let _chat = without.use_model(&chat(), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(without.use_model(&embedding(), LeaseClass::Interactive, Duration::from_secs(2)).await.is_none(), "without the file it waits for the chat");

        let after = arbiter();
        after.observe_size(&chat(), 6 * GB);
        let book = SizeBook::open(&dir.0, NOW + 1000);
        assert_eq!(book.seed(&after), 1, "the embedding record is read back as an estimate; the chat model has a size seen already");
        let _chat = after.use_model(&chat(), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        let beside = after.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await;
        assert!(beside.is_some(), "6 + 1 GB fit: no wait");
    }

    /// A size a server says replaces what was read back, and what was read back
    /// does not replace what a server said (a round before the seed is applied).
    #[test]
    fn a_seen_size_replaces_the_estimate_and_is_not_replaced_by_it() {
        let dir = Dir::new();
        let before = arbiter();
        before.observe_size(&embedding(), 9 * GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        book.follow(&before, &said(&embedding(), "u|m"), &table(), NOW);
        write(&mut book);

        let gpu = arbiter();
        SizeBook::open(&dir.0, NOW).seed(&gpu);
        assert!(gpu.seen_sizes().is_empty(), "an estimate is not a size that was seen");
        gpu.observe_size(&embedding(), GB);
        assert_eq!(gpu.seen_sizes(), [(embedding(), GB)], "the server's word wins");

        let gpu = arbiter();
        gpu.observe_size(&embedding(), GB);
        assert_eq!(SizeBook::open(&dir.0, NOW).seed(&gpu), 0, "already seen: the old size is not taken");
        assert_eq!(gpu.seen_sizes(), [(embedding(), GB)]);
    }

    /// The new size is the one the file then has.
    #[test]
    fn a_new_observation_is_written_over_the_old_record() {
        let dir = Dir::new();
        let gpu = arbiter();
        gpu.observe_size(&embedding(), 9 * GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        book.follow(&gpu, &said(&embedding(), "u|m"), &table(), NOW);
        write(&mut book);
        gpu.observe_size(&embedding(), GB);
        assert!(book.follow(&gpu, &said(&embedding(), "u|m"), &table(), NOW + 1));
        write(&mut book);
        assert_eq!(SizeBook::open(&dir.0, NOW + 2).sizes(), HashMap::from([(embedding(), GB)]));
    }

    /// The file is written when something changed, not at every round.
    #[test]
    fn nothing_is_written_while_nothing_changes() {
        let dir = Dir::new();
        let gpu = arbiter();
        gpu.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        let seen = said(&embedding(), "u|m");
        assert!(book.follow(&gpu, &seen, &table(), NOW));
        write(&mut book);
        assert!(!book.follow(&gpu, &seen, &table(), NOW + 10_000), "the same size again");
        assert!(book.pending().is_none());
        assert!(!book.follow(&gpu, &seen, &table(), NOW + DAY - 1), "less than a day");
        assert!(book.follow(&gpu, &seen, &table(), NOW + DAY), "the day's renewal of its time");
        write(&mut book);
        assert!(!book.follow(&gpu, &seen, &table(), NOW + DAY + 1));
    }

    /// A model the server now names another way is not what the size was of.
    #[tokio::test(start_paused = true)]
    async fn an_estimate_of_another_model_is_taken_back() {
        let dir = Dir::new();
        let before = arbiter();
        before.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        book.follow(&before, &said(&embedding(), &identity("http://h:1", "bge-m3.gguf")), &table(), NOW);
        write(&mut book);

        let gpu = arbiter();
        gpu.observe_size(&chat(), 6 * GB);
        let mut book = SizeBook::open(&dir.0, NOW + 1);
        book.seed(&gpu);
        let _chat = gpu.use_model(&chat(), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.fits_now(&embedding()));
        // The service is up, not loaded, and says a bigger model file.
        let mut seen = Seen::default();
        seen.stated.insert(embedding(), identity("http://h:1", "qwen3-embedding-8b.gguf"));
        book.follow(&gpu, &seen, &table(), NOW + 2);
        assert!(!gpu.fits_now(&embedding()), "the estimate is gone: unknown, one at a time");
        write(&mut book);
        assert!(!SizeBook::open(&dir.0, NOW + 3).sizes().contains_key(&embedding()), "and not kept");
    }

    /// A model of the same identity keeps its estimate.
    #[test]
    fn an_estimate_of_the_same_model_stays() {
        let dir = Dir::new();
        let before = arbiter();
        before.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        book.follow(&before, &said(&embedding(), &identity("http://h:1", "bge-m3.gguf")), &table(), NOW);
        write(&mut book);
        let gpu = arbiter();
        let mut book = SizeBook::open(&dir.0, NOW + 1);
        book.seed(&gpu);
        let mut seen = Seen::default();
        seen.stated.insert(embedding(), identity("http://h:1/", "bge-m3.gguf"));
        book.follow(&gpu, &seen, &table(), NOW + 2);
        assert!(gpu.drop_estimate(&embedding()), "still an estimate");
    }

    /// Values that cannot be right are not read back: 0, below the least, above
    /// the most, negative, not a number; nor are a file of another version, one
    /// that is not JSON, and records past [`KEEP`]. The file is made again.
    #[test]
    fn broken_huge_negative_and_zero_values_are_not_read_back() {
        let dir = Dir::new();
        let record = |model: &str, size: serde_json::Value, seen_at: i64| {
            serde_json::json!({"group": "gpu1", "service": "s", "model": model, "size": size, "identity": "u|m", "seen_at": seen_at})
        };
        let file = serde_json::json!({"version": VERSION, "models": [
            record("good", (GB).into(), NOW - 1000),
            record("zero", 0.into(), NOW),
            record("tiny", (MIN_BYTES - 1).into(), NOW),
            record("huge", (MAX_BYTES + 1).into(), NOW),
            record("negative", (-5).into(), NOW),
            record("float", 1.5.into(), NOW),
            record("text", "big".into(), NOW),
            record("old", GB.into(), NOW - 31 * DAY),
            record("future", GB.into(), NOW + 400 * DAY),
            {"group": "gpu1"},
            "nonsense",
        ]});
        std::fs::write(dir.0.join(FILE), file.to_string()).unwrap();
        let mut book = SizeBook::open(&dir.0, NOW);
        assert_eq!(book.sizes(), HashMap::from([(ModelKey::new("gpu1", "s", "good"), GB)]));
        let gpu = arbiter();
        assert_eq!(book.seed(&gpu), 1);
        write(&mut book);
        assert_eq!(SizeBook::open(&dir.0, NOW).sizes().len(), 1, "the bad records are gone from the file");

        for text in ["not json", "{\"version\": 99, \"models\": []}", "{\"version\": 1}", ""] {
            std::fs::write(dir.0.join(FILE), text).unwrap();
            let book = SizeBook::open(&dir.0, NOW);
            assert!(book.sizes().is_empty(), "{text:?}");
            assert!(book.pending().is_some(), "{text:?}: made again at the next write");
        }
    }

    /// A model not seen in this run goes when its row is no longer in the table
    /// or when it is old; one seen in this run stays; an empty table (it could not
    /// be read) forgets nothing.
    #[test]
    fn records_of_gone_rows_and_old_ones_are_swept() {
        let dir = Dir::new();
        let gpu = arbiter();
        gpu.observe_size(&chat(), 6 * GB);
        gpu.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&dir.0, NOW);
        let both = {
            let mut seen = said(&chat(), "a|b");
            seen.observed.extend(said(&embedding(), "c|d").observed);
            seen
        };
        book.follow(&gpu, &both, &table(), NOW);
        write(&mut book);

        // A new run has seen neither yet (they were read back).
        let gpu = arbiter();
        let mut book = SizeBook::open(&dir.0, NOW + DAY);
        book.seed(&gpu);
        let nothing = Seen::default();
        assert!(!book.follow(&gpu, &nothing, &HashSet::new(), NOW + DAY), "a table that could not be read forgets nothing");
        assert_eq!(book.sizes().len(), 2);
        assert!(book.follow(&gpu, &nothing, &HashSet::from([chat()]), NOW + DAY), "the embedding row is gone");
        assert_eq!(book.sizes(), HashMap::from([(chat(), 6 * GB)]));
        // The chat model is in the table and not seen for longer than KEEP.
        assert!(book.follow(&gpu, &nothing, &HashSet::from([chat()]), NOW + 31 * DAY));
        assert!(book.sizes().is_empty(), "old");
    }

    /// A write that fails does not stop anything: the round goes on, the records
    /// stay different from the file, and the next write is tried.
    #[test]
    fn a_failed_write_is_not_fatal_and_is_tried_again() {
        let dir = Dir::new();
        let missing = dir.0.join("not-there");
        let gpu = arbiter();
        gpu.observe_size(&embedding(), GB);
        let mut book = SizeBook::open(&missing, NOW);
        book.follow(&gpu, &said(&embedding(), "u|m"), &table(), NOW);
        let job = book.pending().unwrap();
        let result = job.run();
        assert!(result.is_err(), "the directory is not there");
        book.written(result);
        assert!(book.pending().is_some(), "still to write");
        std::fs::create_dir_all(&missing).unwrap();
        write(&mut book);
        assert_eq!(SizeBook::open(&missing, NOW).sizes().len(), 1);
        assert!(!missing.join("model-sizes.json.tmp").exists(), "no half file is left");
    }
}
