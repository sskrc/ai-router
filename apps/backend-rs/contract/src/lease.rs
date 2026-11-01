//! Who is asking for a place on a GPU, most urgent first.

use serde::{Deserialize, Serialize};

/// Who is asking, most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LeaseClass {
    /// A chat turn, or a tool the turn runs.
    Interactive,
    /// A job a user started and waits for: an upscale, a conversion.
    UserJob,
    /// Indexing.
    Batch,
}
