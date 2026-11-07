//! Who a turn runs for, as the harness knows them: a number.
//!
//! The harness keys what it keeps (the user's slots among a row's calls, the
//! cards waiting for a click, the runs of approved cards, the caller's tools)
//! by a `u32`. The chat server's holders are a token and, for an app with many
//! users, the end user the caller named, so the number is made here for the
//! holder's name, and means that holder for as long as a turn (or a click) holds
//! it. A number is never given twice in a process; the table keeps only the
//! holders that are running, so a caller that names a million end users does
//! not grow it.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Users {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: u32,
    /// The holder's number and how many guards hold it.
    by_owner: HashMap<String, (u32, usize)>,
    by_uid: HashMap<u32, String>,
}

/// What keeps a holder's number meaning that holder.
pub struct UserGuard {
    users: Arc<Users>,
    uid: u32,
    owner: String,
}

impl UserGuard {
    pub fn uid(&self) -> u32 {
        self.uid
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }
}

impl Clone for UserGuard {
    fn clone(&self) -> Self {
        self.users.enter(&self.owner)
    }
}

impl Drop for UserGuard {
    fn drop(&mut self) {
        let mut inner = self.users.inner.lock();
        if let Some((uid, held)) = inner.by_owner.get_mut(&self.owner) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                let uid = *uid;
                inner.by_owner.remove(&self.owner);
                inner.by_uid.remove(&uid);
            }
        }
    }
}

impl Users {
    /// The holder `owner`, for as long as the guard lives.
    pub fn enter(self: &Arc<Self>, owner: &str) -> UserGuard {
        let mut inner = self.inner.lock();
        let uid = match inner.by_owner.get_mut(owner) {
            Some((uid, held)) => {
                *held += 1;
                *uid
            }
            None => {
                inner.next = inner.next.wrapping_add(1).max(1);
                let uid = inner.next;
                inner.by_owner.insert(owner.to_string(), (uid, 1));
                inner.by_uid.insert(uid, owner.to_string());
                uid
            }
        };
        UserGuard { users: self.clone(), uid, owner: owner.to_string() }
    }

    /// Whose a number is, while somebody holds it.
    pub fn owner_of(&self, uid: u32) -> Option<String> {
        self.inner.lock().by_uid.get(&uid).cloned()
    }

    #[cfg(test)]
    pub fn holders(&self) -> usize {
        self.inner.lock().by_owner.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A holder has one number while it is held, and the table forgets it
    /// afterwards; a holder that comes back is another number, never one that
    /// meant someone else.
    #[test]
    fn a_number_means_its_holder_while_it_is_held() {
        let users = Arc::new(Users::default());
        let first = users.enter("token-a");
        let again = users.enter("token-a");
        let other = users.enter("token-b");
        assert_eq!(first.uid(), again.uid());
        assert_ne!(first.uid(), other.uid());
        assert_eq!(users.owner_of(other.uid()).as_deref(), Some("token-b"));
        let old = first.uid();
        drop(first);
        assert_eq!(users.owner_of(old).as_deref(), Some("token-a"), "still held by the second guard");
        drop(again);
        assert_eq!(users.owner_of(old), None);
        let back = users.enter("token-a");
        assert_ne!(back.uid(), old);
        assert_eq!(users.holders(), 2);
    }
}
