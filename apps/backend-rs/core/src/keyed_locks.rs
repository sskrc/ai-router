//! One async lock per key, made when it is first asked for and dropped once
//! nobody holds or waits for it, so the map stays as small as what is being
//! worked on. Whoever owns the work owns the locks (an album's sharing, a
//! derivative's output path, a file's probe).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

pub struct KeyedLocks<K> {
    locks: parking_lot::Mutex<HashMap<K, Arc<tokio::sync::Mutex<()>>>>,
}

impl<K> Default for KeyedLocks<K> {
    fn default() -> Self {
        Self { locks: parking_lot::Mutex::new(HashMap::new()) }
    }
}

impl<K: Eq + Hash> KeyedLocks<K> {
    /// The lock of `key`, waited for.
    pub async fn lock(&self, key: K) -> tokio::sync::OwnedMutexGuard<()> {
        self.handle(key).lock_owned().await
    }

    /// The lock of `key` if nobody holds it now.
    pub fn try_lock(&self, key: K) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        self.handle(key).try_lock_owned().ok()
    }

    fn handle(&self, key: K) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock();
        // A key nobody holds or waits for needs no entry.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        locks.entry(key).or_default().clone()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.locks.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_key_is_held_by_one_at_a_time_and_forgotten_when_free() {
        let locks = KeyedLocks::default();
        let held = locks.lock(1).await;
        assert!(locks.try_lock(1).is_none());
        assert!(locks.try_lock(2).is_some());
        drop(held);
        let again = locks.try_lock(1);
        assert!(again.is_some());
        drop(again);
        let _other = locks.lock(3).await;
        assert_eq!(locks.len(), 1, "only the key held now has an entry");
    }
}
