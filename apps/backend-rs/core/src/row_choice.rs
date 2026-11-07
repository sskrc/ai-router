//! Which of several rows takes a piece of work
//! (ai-purpose-assignments-2026-10-26.md).
//!
//! A use may run on more than one row: the subtitles' translation on the
//! rows assigned to it, speech, separation and the generators on every row
//! of their family. Each piece of work (a translation, a reading, a job)
//! asks here once and holds the [`RowUse`] it is given until it ends. A chat
//! turn runs on its one row (the user's, else the default,
//! ai-chat-default-single-2026-10-26.md) and holds a use of it too, so the
//! others count it. The order:
//!
//! 1. a row whose server the last liveness round found down goes last (one
//!    not asked yet counts as up);
//! 2. then the row whose group has the least work: the uses this process
//!    lent on it, plus one while another holds the group in the GPU arbiter
//!    (an index batch, a job of another process);
//! 3. then the table's order. Not taken in turns: an idle table sends the
//!    work to the same row, so no model is loaded again and no prompt cache
//!    is thrown away. The next row takes the work only when the first is
//!    busy.
//!
//! The index's captions do not ask here: their batches go to a free group
//! through the stage runner (`workers::stage_batch`).
//!
//! The choice lives in `ai-router-core` so the AI-Router makes it the same way
//! (ai-router-2026-11-01.md section 6): the liveness it reads is a trait
//! ([`RowLiveness`]) that each process answers from its own register.

use crate::config::{AiEndpoint, LlmModel};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

/// What the choice asks of a register of liveness: whether the server of a
/// row may be given work. A server not asked yet counts as up; one the last
/// round found down does not.
pub trait RowLiveness {
    fn answers(&self, service: &str, url: &str) -> bool;
}

impl<T: RowLiveness + ?Sized> RowLiveness for Arc<T> {
    fn answers(&self, service: &str, url: &str) -> bool {
        (**self).answers(service, url)
    }
}

/// What the choice reads of a row.
pub trait Row {
    fn service(&self) -> &str;
    fn url(&self) -> &str;
    fn group(&self) -> &str;
}

impl Row for AiEndpoint {
    fn service(&self) -> &str {
        &self.service
    }
    fn url(&self) -> &str {
        &self.url
    }
    fn group(&self) -> &str {
        &self.group
    }
}

impl<T: Row + ?Sized> Row for &T {
    fn service(&self) -> &str {
        (**self).service()
    }
    fn url(&self) -> &str {
        (**self).url()
    }
    fn group(&self) -> &str {
        (**self).group()
    }
}

impl Row for LlmModel {
    fn service(&self) -> &str {
        self.provider.as_str()
    }
    fn url(&self) -> &str {
        &self.url
    }
    fn group(&self) -> &str {
        &self.group
    }
}

/// The work running now, by group.
#[derive(Default)]
pub struct RowChoice {
    running: Mutex<HashMap<String, usize>>,
}

/// A piece of work on a row's group; counted until dropped.
pub struct RowUse {
    choice: Arc<RowChoice>,
    group: String,
}

impl Drop for RowUse {
    fn drop(&mut self) {
        let mut running = self.choice.running.lock();
        if let Some(count) = running.get_mut(&self.group) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                running.remove(&self.group);
            }
        }
    }
}

impl std::fmt::Debug for RowUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowUse").field("group", &self.group).finish()
    }
}

impl RowChoice {
    /// The row of `rows` to run a piece of work on, and its use; `None` when
    /// `rows` is empty.
    pub fn pick<'a, T: Row, L: RowLiveness + ?Sized>(self: &Arc<Self>, liveness: &L, rows: &'a [T]) -> Option<(&'a T, RowUse)> {
        self.pick_index(liveness, rows).map(|(index, used)| (&rows[index], used))
    }

    /// [`Self::pick`], by the row's place in `rows`.
    pub fn pick_index<T: Row, L: RowLiveness + ?Sized>(self: &Arc<Self>, liveness: &L, rows: &[T]) -> Option<(usize, RowUse)> {
        self.pick_index_unless(liveness, rows, |_| false)
    }

    /// [`Self::pick_index`] with rows that cannot take the work now
    /// (`saturated`: a model row whose slots are all held) after those that
    /// can, and before the group's work counts: a row that would have to
    /// wait goes last, whichever group it is on.
    pub fn pick_index_unless<T: Row, L: RowLiveness + ?Sized>(
        self: &Arc<Self>,
        liveness: &L,
        rows: &[T],
        saturated: impl Fn(&T) -> bool,
    ) -> Option<(usize, RowUse)> {
        let held = held_groups();
        let index = {
            let running = self.running.lock();
            best(
                rows,
                |row| !liveness.answers(row.service(), row.url()),
                saturated,
                |group| running.get(group).copied().unwrap_or(0) + usize::from(held.iter().any(|name| name == group)),
            )?
        };
        Some((index, self.use_group(rows[index].group())))
    }

    /// A use of `row`'s group, for work whose row was decided elsewhere (the
    /// chat's row).
    pub fn use_row<T: Row>(self: &Arc<Self>, row: &T) -> RowUse {
        self.use_group(row.group())
    }

    fn use_group(self: &Arc<Self>, group: &str) -> RowUse {
        *self.running.lock().entry(group.to_string()).or_insert(0) += 1;
        RowUse { choice: self.clone(), group: group.to_string() }
    }
}

/// The groups another holds in the GPU arbiter and has not lent to the chat.
/// The chat's own claims are not counted: its turns hold a [`RowUse`].
fn held_groups() -> Vec<String> {
    crate::arbiter::arbiter()
        .gpu
        .snapshot()
        .into_iter()
        .filter(|group| group.holder.as_ref().is_some_and(|holder| !holder.yielded))
        .map(|group| group.group)
        .collect()
}

/// The index of the row to use: up before down, then one that can take the
/// work now before one that would wait, then the least work on its group,
/// then the table's order.
fn best<T: Row>(rows: &[T], down: impl Fn(&T) -> bool, saturated: impl Fn(&T) -> bool, work: impl Fn(&str) -> usize) -> Option<usize> {
    rows.iter().enumerate().min_by_key(|(index, row)| (down(row), saturated(row), work(row.group()), *index)).map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(groups: &[&str]) -> Vec<AiEndpoint> {
        groups.iter().enumerate().map(|(at, group)| AiEndpoint::new("kokoro", &format!("http://10.0.0.{at}:8605"), group)).collect()
    }

    /// Idle, the first row; busy, the next; a down row only when none is up.
    #[test]
    fn a_row_is_picked_up_then_least_busy_then_first() {
        let table = rows(&["gpu1", "gpu2", "gpu3"]);
        let none = |_: &str| 0;
        assert_eq!(best(&table, |_| false, |_| false, none), Some(0), "idle: the table's first");
        assert_eq!(best(&table, |row| row.group == "gpu1", |_| false, none), Some(1), "a down row goes last");
        assert_eq!(best(&table, |_| true, |_| false, none), Some(0), "all down: still one, the first");
        assert_eq!(best(&table, |_| false, |_| false, |group| usize::from(group == "gpu1")), Some(1), "a busy group spills to the next");
        assert_eq!(best(&table, |_| false, |_| false, |group| if group == "gpu3" { 0 } else { 2 }), Some(2));
        assert_eq!(best(&rows(&[]), |_| false, |_| false, none), None);
        assert_eq!(best(&table, |_| false, |row| row.group == "gpu1", none), Some(1), "a row that would wait goes after one that would not");
        assert_eq!(best(&table, |row| row.group == "gpu2", |row| row.group == "gpu1", none), Some(2), "down is worse than waiting for a slot");
        assert_eq!(best(&table, |_| false, |_| true, none), Some(0), "all would wait: the group's work, then the order");
    }

    /// A use counts on its group until dropped, and the next pick goes to
    /// another group while it runs; two rows of one group share the count.
    #[test]
    fn a_use_counts_on_its_group_until_dropped() {
        let choice = Arc::new(RowChoice::default());
        let table = rows(&["gpu1", "gpu1", "gpu2"]);
        let pick = |choice: &Arc<RowChoice>| {
            let running = choice.running.lock();
            best(&table, |_| false, |_| false, |group| running.get(group).copied().unwrap_or(0))
        };
        let first = choice.use_row(&table[0]);
        assert_eq!(pick(&choice), Some(2), "gpu1 is busy, its second row too");
        let second = choice.use_row(&table[2]);
        assert_eq!(pick(&choice), Some(0), "both busy alike: the table's order");
        drop(first);
        assert_eq!(pick(&choice), Some(0));
        drop(second);
        assert!(choice.running.lock().is_empty());
    }
}
