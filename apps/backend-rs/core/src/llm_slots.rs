//! How many calls each model row takes at once (chat-features-2026-10-22.md
//! L).
//!
//! Tasks run side by side, and before this several could land on one row:
//! a llama-server with one slot queued them, and the queued ones ran out of
//! time. Now every call of a row (the conversation's step, a task's child,
//! the title, a translation) holds one of the row's `max_parallel` slots
//! while it calls, and only while it calls: a parent waiting for its
//! children holds none, so a row of one slot still runs the parent and the
//! children one after another. The index's captions wait in the GPU
//! arbiter's own queue and are not counted here.
//!
//! Which row of a bundle takes a turn asks whether a row's slots are free
//! ([`LlmSlots::is_free`], `llm_bundles`); the AI-Router holds the same
//! slots for its own callers (ai-router-2026-11-01.md section 6).

use crate::config::LlmModel;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The slots, by row id. A row whose `max_parallel` was changed gets a new
/// set at its next call; the calls holding the old one finish on it.
#[derive(Default)]
pub struct LlmSlots {
    rows: Mutex<HashMap<String, (usize, Arc<Semaphore>)>>,
}

impl LlmSlots {
    /// One of `row`'s slots, waited for; let go when dropped.
    pub async fn acquire(&self, row: &LlmModel) -> OwnedSemaphorePermit {
        let limit = row.max_parallel.max(1);
        let semaphore = {
            let mut rows = self.rows.lock();
            let entry = rows.entry(row.id.clone()).or_insert_with(|| (limit, Arc::new(Semaphore::new(limit))));
            if entry.0 != limit {
                *entry = (limit, Arc::new(Semaphore::new(limit)));
            }
            entry.1.clone()
        };
        semaphore.acquire_owned().await.expect("a row's slots are never closed")
    }

    /// Whether a call on `row` would not wait now: one of its slots is free
    /// (a row not called yet has all of them).
    pub fn is_free(&self, row: &LlmModel) -> bool {
        let limit = row.max_parallel.max(1);
        match self.rows.lock().get(&row.id) {
            Some((held_limit, semaphore)) if *held_limit == limit => semaphore.available_permits() > 0,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn row(id: &str, max_parallel: Option<u32>) -> LlmModel {
        let mut spec = serde_json::json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": id, "id": id});
        if let Some(limit) = max_parallel {
            spec["max_parallel"] = serde_json::json!(limit);
        }
        crate::config::llm_models(&crate::config::parse_ai_endpoints(&serde_json::json!([spec]).to_string()), &Default::default()).remove(0)
    }

    async fn waits(slots: &LlmSlots, row: &LlmModel) -> bool {
        tokio::time::timeout(Duration::from_millis(50), slots.acquire(row)).await.is_err()
    }

    /// A row takes one call at a time by default; another row does not wait
    /// for it; a raised limit takes effect at the next call.
    #[tokio::test]
    async fn a_row_takes_its_limit_and_no_more() {
        let slots = LlmSlots::default();
        let one = row("a", None);
        let held = slots.acquire(&one).await;
        assert!(waits(&slots, &one).await, "a second call on a row of one slot waits");
        assert!(!waits(&slots, &row("b", None)).await, "another row does not wait");
        assert!(!slots.is_free(&one), "the one slot is held");
        assert!(slots.is_free(&row("b", None)), "another row is free");
        drop(held);
        assert!(slots.is_free(&one) && !waits(&slots, &one).await);

        let two = row("a", Some(2));
        let first = slots.acquire(&two).await;
        let second = slots.acquire(&two).await;
        assert!(waits(&slots, &two).await);
        drop((first, second));
    }
}
