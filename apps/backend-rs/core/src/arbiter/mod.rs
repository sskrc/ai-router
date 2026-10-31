//! The one arbiter of the machine's scarce resources
//! (architecture-review-arbiter-2026-10-17.md AR-42): the GPU groups
//! ([`gpu`]) with the models each has loaded ([`models`], ai-router-2026-11-01.md
//! section 3) and the pool of heavy media processing ([`media`]). Whoever
//! uses one asks here: a stage batch and the chat's transcription tool for a
//! group, the upscaler for the local device, an NVENC encode for a share of
//! it, every ffmpeg and ImageMagick run for a media slot. Another process
//! (the index worker) asks through the backend's internal API
//! ([`protocol`]). These were three systems with their own rules: the media
//! gate, the task queue's slot table with the chat's priority and yield
//! marks, and the upscaler's own semaphore, which no other user knew of.
//!
//! How work is handed out, and which mechanism takes what, is the table in
//! docs/architecture.md.

pub mod gpu;
pub mod media;
pub mod models;
pub mod protocol;

use gpu::{GpuGroupSnapshot, GpuGroups};
use media::{MediaJobGate, MediaJobSnapshot};
use models::{Evictor, ModelRenewed};
use protocol::{ArbiterResult, GpuClient, GpuRequest, ModelRequest, MAX_LEASE_SECONDS, MAX_WAIT_SECONDS};
use std::sync::OnceLock;
use std::sync::Arc;
use std::time::Duration;

pub struct Arbiter {
    pub gpu: GpuGroups,
    pub media: MediaJobGate,
    /// Where the group of this machine's GPU comes from: the endpoint table
    /// as it is now, wired by the app ([`Arbiter::read_local_group_from`]).
    local_group: OnceLock<Box<dyn Fn() -> String + Send + Sync>>,
}

static ARBITER: OnceLock<Arbiter> = OnceLock::new();

/// This process's arbiter. In another process than the backend, its media
/// pool is not used ([`media::use_backend_gate`]) and its GPU groups are the
/// backend's, through [`GpuClient`].
pub fn arbiter() -> &'static Arbiter {
    ARBITER.get_or_init(|| {
        let slots = media::configured_slot_count();
        tracing::info!(slots, "media pool: convert(image) > convert(media) > thumbnail > preview > index");
        Arbiter { gpu: GpuGroups::default(), media: MediaJobGate::new(slots), local_group: OnceLock::new() }
    })
}

/// What the arbiter holds and who waits, for the dashboard.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ArbiterSnapshot {
    pub gpu: Vec<GpuGroupSnapshot>,
    pub media: MediaJobSnapshot,
}

impl Arbiter {
    pub fn snapshot(&self) -> ArbiterSnapshot {
        ArbiterSnapshot { gpu: self.gpu.snapshot(), media: self.media.snapshot() }
    }

    /// The app tells the arbiter once where the endpoint table is, so the
    /// local group follows the table's edits.
    pub fn read_local_group_from(&self, source: impl Fn() -> String + Send + Sync + 'static) {
        let _ = self.local_group.set(Box::new(source));
    }

    /// The one who unloads models when another needs the room, given once by
    /// the owner of the arbiter ([`models::Evictor`]).
    pub fn set_evictor(&self, evictor: Arc<dyn Evictor>) {
        self.gpu.set_evictor(evictor);
    }

    /// The group of this machine's GPU now ([`local_group`]).
    pub fn local_group(&self) -> String {
        self.local_group.get().map(|source| source()).unwrap_or_else(|| LOCAL_GROUP.to_string())
    }
}

/// The group of this machine's own GPU: the group of the AI services on the
/// loopback, or, with none here (they run on an AI node), a group of its
/// own that only this machine's users (the upscaler, NVENC) share.
pub fn local_group(endpoints: &[crate::config::AiEndpoint]) -> String {
    endpoints
        .iter()
        .find(|endpoint| crate::loopback_owner::is_loopback_url(&endpoint.url))
        .map(|endpoint| endpoint.group.clone())
        .unwrap_or_else(|| LOCAL_GROUP.to_string())
}

/// [`local_group`] when no AI service runs on this machine.
pub const LOCAL_GROUP: &str = "local";

/// This process's GPU groups, owned, for a worker that hands them to the
/// tasks it spawns (the photo index's batches).
pub fn local_gpu() -> std::sync::Arc<dyn GpuClient> {
    std::sync::Arc::new(LocalGpu)
}

/// [`arbiter`]'s groups, as an owned [`GpuClient`].
struct LocalGpu;

#[async_trait::async_trait]
impl GpuClient for LocalGpu {
    async fn acquire_gpu(&self, request: &GpuRequest) -> ArbiterResult<Option<String>> {
        arbiter().gpu.acquire_gpu(request).await
    }
    async fn renew_gpu(&self, group: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<bool> {
        arbiter().gpu.renew_gpu(group, holder, lease_seconds).await
    }
    async fn release_gpu(&self, group: &str, holder: &str) -> ArbiterResult<()> {
        arbiter().gpu.release_gpu(group, holder).await
    }
    async fn wait_free(&self, groups: &[String], wait_seconds: u64) -> ArbiterResult<bool> {
        GpuClient::wait_free(&arbiter().gpu, groups, wait_seconds).await
    }
    async fn set_yielded(&self, group: &str, holder: &str, yielded: bool) -> ArbiterResult<()> {
        GpuClient::set_yielded(&arbiter().gpu, group, holder, yielded).await
    }
    async fn wait_claims_over(&self, group: &str, wait_seconds: u64) -> ArbiterResult<bool> {
        GpuClient::wait_claims_over(&arbiter().gpu, group, wait_seconds).await
    }
    async fn release_holder(&self, holder: &str) -> ArbiterResult<()> {
        GpuClient::release_holder(&arbiter().gpu, holder).await
    }
    async fn acquire_model(&self, request: &ModelRequest) -> ArbiterResult<Option<String>> {
        arbiter().gpu.acquire_model(request).await
    }
    async fn renew_model(&self, use_id: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<ModelRenewed> {
        GpuClient::renew_model(&arbiter().gpu, use_id, holder, lease_seconds).await
    }
    async fn release_model(&self, use_id: &str, holder: &str) -> ArbiterResult<()> {
        GpuClient::release_model(&arbiter().gpu, use_id, holder).await
    }
}

fn wait(seconds: u64) -> Duration {
    Duration::from_secs(seconds.min(MAX_WAIT_SECONDS))
}

fn lease(seconds: u64) -> Duration {
    Duration::from_secs(seconds.clamp(1, MAX_LEASE_SECONDS))
}

/// The backend's own groups, for a worker in this process and, through
/// `api::arbiter`, for the index worker.
#[async_trait::async_trait]
impl GpuClient for GpuGroups {
    async fn acquire_gpu(&self, request: &GpuRequest) -> ArbiterResult<Option<String>> {
        Ok(self
            .acquire(&request.groups, &request.holder, request.class, Some(lease(request.lease_seconds)), wait(request.wait_seconds))
            .await)
    }

    async fn renew_gpu(&self, group: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<bool> {
        Ok(self.renew(group, holder, lease(lease_seconds)))
    }

    async fn release_gpu(&self, group: &str, holder: &str) -> ArbiterResult<()> {
        self.release(group, holder);
        Ok(())
    }

    async fn wait_free(&self, groups: &[String], wait_seconds: u64) -> ArbiterResult<bool> {
        Ok(GpuGroups::wait_free(self, groups, wait(wait_seconds)).await)
    }

    async fn set_yielded(&self, group: &str, holder: &str, yielded: bool) -> ArbiterResult<()> {
        GpuGroups::set_yielded(self, group, holder, yielded);
        Ok(())
    }

    async fn wait_claims_over(&self, group: &str, wait_seconds: u64) -> ArbiterResult<bool> {
        Ok(GpuGroups::wait_claims_over(self, group, wait(wait_seconds)).await)
    }

    async fn release_holder(&self, holder: &str) -> ArbiterResult<()> {
        GpuGroups::release_holder(self, holder);
        Ok(())
    }

    async fn acquire_model(&self, request: &ModelRequest) -> ArbiterResult<Option<String>> {
        Ok(self
            .use_model_leased(&request.key, request.class, &request.holder, lease(request.lease_seconds), wait(request.wait_seconds))
            .await)
    }

    async fn renew_model(&self, use_id: &str, holder: &str, lease_seconds: u64) -> ArbiterResult<ModelRenewed> {
        Ok(GpuGroups::renew_model(self, use_id, holder, lease(lease_seconds)))
    }

    async fn release_model(&self, use_id: &str, holder: &str) -> ArbiterResult<()> {
        GpuGroups::release_model(self, use_id, holder);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_group_is_the_loopback_services_group() {
        use crate::config::AiEndpoint;
        let remote = AiEndpoint::new("ollama", "http://10.0.0.9:11434", "H100");
        let local = AiEndpoint::new("yomitoku", "http://127.0.0.1:8601", "gpu1");
        assert_eq!(local_group(&[remote.clone(), local]), "gpu1");
        assert_eq!(local_group(&[remote]), LOCAL_GROUP, "no AI service on this machine");
    }

    /// The dashboard's types are made from the snapshot's.
    #[test]
    fn the_frontend_types_are_generated_from_the_snapshot() {
        use ts_rs::TS;
        let cfg = ts_rs::Config::new().with_large_int("number");
        let exported = |declaration: String| match declaration.strip_prefix("type ") {
            Some(rest) => format!("export type {rest}\n\n"),
            None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
        };
        let mut out = String::from(
            "// Made from apps/backend-rs/core/src/arbiter/mod.rs by its test\n\
             // `the_frontend_types_are_generated_from_the_snapshot`. Not to be edited:\n\
             // run `RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.\n\n",
        );
        for declaration in [
            gpu::LeaseClass::decl(&cfg),
            gpu::HolderSnapshot::decl(&cfg),
            models::ModelSnapshot::decl(&cfg),
            GpuGroupSnapshot::decl(&cfg),
            media::MediaClassSnapshot::decl(&cfg),
            MediaJobSnapshot::decl(&cfg),
            ArbiterSnapshot::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        let out = out.trim_end().to_string() + "\n";
        let path = std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../frontend-web/src/types/arbiter.generated.ts");
        if std::env::var_os("RAG_WRITE_GENERATED").is_some() {
            std::fs::write(&path, &out).unwrap();
        }
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(written == out, "arbiter.generated.ts is not what the snapshot makes: write it again with RAG_WRITE_GENERATED=1 and commit it");
    }
}
