//! The GPU groups: the models each has loaded and who uses them
//! ([`super::models`]).
//!
//! A group is one physical device. Work that needs a model on it asks for a
//! use of that model ([`GpuGroups::use_model`]); the uses wait in the group's
//! queue by class (interactive, then a job a user waits for, then batch work)
//! and in arrival order within one.

use super::models::{ModelSnapshot, ModelTable};
use serde::{Deserialize, Serialize};

pub use ai_contract::lease::LeaseClass;

/// The GPU groups, and the models each has loaded.
#[derive(Default)]
pub struct GpuGroups {
    /// The models each group has loaded (`use_model`).
    pub(super) models: ModelTable,
}

impl GpuGroups {
    pub fn snapshot(&self) -> Vec<GpuGroupSnapshot> {
        let mut snapshot: Vec<GpuGroupSnapshot> = self
            .models
            .snapshot()
            .into_iter()
            .map(|(name, found)| GpuGroupSnapshot { group: name, models: found.models, model_waiting: found.waiting, budget: found.budget })
            .filter(|group| !group.models.is_empty() || group.model_waiting > 0 || group.budget.is_some())
            .collect();
        snapshot.sort_by(|a, b| a.group.cmp(&b.group));
        snapshot
    }
}

/// One group, as the dashboard shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct GpuGroupSnapshot {
    pub group: String,
    /// The models loaded on the group, and how many uses hold each.
    pub models: Vec<ModelSnapshot>,
    /// The requests that wait for the group's models.
    pub model_waiting: usize,
    /// What the models may take of the device (its memory less the margin),
    /// when that is known.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub budget: Option<u64>,
}
