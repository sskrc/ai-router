//! The arbiter's protocol, for another process: the RAG index worker borrows
//! media slots and holds GPU groups through the backend's internal API
//! (`api::arbiter`), the same operations this process calls directly. Each
//! is one request type and one path, here.

use super::gpu::LeaseClass;
use super::models::{ModelKey, ModelRenewed};
use serde::{Deserialize, Serialize};

/// The paths, under the workers' router (`/api/v1/worker/`).
pub mod path {
    pub const MEDIA_ACQUIRE: &str = "arbiter/media/acquire";
    pub const MEDIA_RENEW: &str = "arbiter/media/renew";
    pub const MEDIA_RELEASE: &str = "arbiter/media/release";
    pub const GPU_ACQUIRE: &str = "arbiter/gpu/acquire";
    pub const GPU_RENEW: &str = "arbiter/gpu/renew";
    pub const GPU_RELEASE: &str = "arbiter/gpu/release";
    pub const GPU_FREE: &str = "arbiter/gpu/free";
    pub const GPU_YIELDED: &str = "arbiter/gpu/yielded";
    pub const GPU_CLAIMS: &str = "arbiter/gpu/claims";
    pub const MODEL_ACQUIRE: &str = "arbiter/model/acquire";
    pub const MODEL_RENEW: &str = "arbiter/model/renew";
    pub const MODEL_RELEASE: &str = "arbiter/model/release";
    pub const RELEASE_HOLDER: &str = "arbiter/holder/release";
}

/// The longest a request may wait for a slot, a group or a claim's end;
/// below the client's request timeout.
pub const MAX_WAIT_SECONDS: u64 = 20;
/// The longest a hold of another process lasts without a renewal.
pub const MAX_LEASE_SECONDS: u64 = 4 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaLeaseRequest {
    pub class: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaLeaseGrant {
    pub lease_id: String,
    pub ttl_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaLeaseRef {
    pub lease_id: String,
}

/// Hold the first of `groups` that is free, waiting up to `wait_seconds`;
/// the hold lapses after `lease_seconds` without a renewal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuRequest {
    pub groups: Vec<String>,
    pub holder: String,
    pub class: LeaseClass,
    pub lease_seconds: u64,
    #[serde(default)]
    pub wait_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuGrant {
    pub granted: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuRenewRequest {
    pub group: String,
    pub holder: String,
    pub lease_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuRenewed {
    pub renewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuReleaseRequest {
    pub group: String,
    pub holder: String,
}

/// Whether one of `groups` is free, waiting up to `wait_seconds`; takes
/// nothing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuFreeRequest {
    pub groups: Vec<String>,
    pub wait_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuFree {
    pub free: bool,
}

/// The holder paused for a chat claim, or went on again.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuYieldRequest {
    pub group: String,
    pub holder: String,
    pub yielded: bool,
}

/// Whether a chat claim on `group` is live, waiting up to `wait_seconds`
/// for it to end.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuClaimsQuery {
    pub group: String,
    #[serde(default)]
    pub wait_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuClaims {
    pub claimed: bool,
}

/// Use `key` (a model of a group), waiting up to `wait_seconds`; the use
/// lapses after `lease_seconds` without a renewal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRequest {
    pub key: ModelKey,
    pub holder: String,
    pub class: LeaseClass,
    pub lease_seconds: u64,
    #[serde(default)]
    pub wait_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelGrant {
    /// The use to renew and give back; `None` when it did not come in time.
    pub use_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRenewRequest {
    pub use_id: String,
    pub holder: String,
    pub lease_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelReleaseRequest {
    pub use_id: String,
    pub holder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseHolderRequest {
    pub holder: String,
}

/// A failure of the way to the arbiter (HTTP).
pub type ArbiterResult<T> = Result<T, String>;

/// The GPU groups as a stage batch sees them: the backend's own arbiter
/// ([`super::gpu::GpuGroups`]) and the index worker's HTTP client both
/// implement it.
#[async_trait::async_trait]
pub trait GpuClient: Send + Sync {
    /// The group granted, if any (see [`GpuRequest`]).
    async fn acquire_gpu(&self, request: &GpuRequest) -> ArbiterResult<Option<String>>;
    async fn renew_gpu(&self, group: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<bool>;
    async fn release_gpu(&self, group: &str, holder: &str) -> ArbiterResult<()>;
    async fn wait_free(&self, groups: &[String], wait_seconds: u64) -> ArbiterResult<bool>;
    async fn set_yielded(&self, group: &str, holder: &str, yielded: bool) -> ArbiterResult<()>;
    /// Whether a chat claim on `group` is still live (see [`GpuClaimsQuery`]).
    async fn wait_claims_over(&self, group: &str, wait_seconds: u64) -> ArbiterResult<bool>;
    async fn release_holder(&self, holder: &str) -> ArbiterResult<()>;
    /// The id of the use of a model granted, if any (see [`ModelRequest`]).
    async fn acquire_model(&self, request: &ModelRequest) -> ArbiterResult<Option<String>>;
    /// Extends the use; says whether it still holds and whether a more
    /// urgent model waits for the batch to let go.
    async fn renew_model(&self, use_id: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<ModelRenewed>;
    async fn release_model(&self, use_id: &str, holder: &str) -> ArbiterResult<()>;
}

#[cfg(test)]
mod tests {
    /// A path of the arbiter's protocol is written here and nowhere else.
    #[test]
    fn the_paths_are_written_here_only() {
        use crate::source_scan::{production_lines, rust_sources};
        let literal = regex::Regex::new(r#""(?:/api/v1/worker/)?(?:arbiter/|media-jobs/)"#).unwrap();
        let mut found = Vec::new();
        for (rel, file) in rust_sources() {
            if rel == "core/src/arbiter/protocol.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in production_lines(&text) {
                if literal.is_match(line) {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "an arbiter path written outside the protocol:\n{}", found.join("\n"));
    }
}
