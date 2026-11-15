//! The one arbiter of the machine's scarce resources
//! (architecture-review-arbiter-2026-10-17.md AR-42): the GPU groups
//! ([`gpu`]) with the models each has loaded ([`models`], ai-router-2026-11-01.md
//! section 3) and the pool of heavy media processing ([`media`]). Whoever
//! uses one asks here: a call for a use of its model, the upscaler for the
//! local device, every ffmpeg and ImageMagick run for a media slot. These were
//! three systems with their own rules: the media gate, the task queue's slot
//! table with the chat's priority and yield marks (gone with the chat,
//! chat-product-split-2026-11-07.md A1), and the upscaler's own semaphore,
//! which no other user knew of.

pub mod gpu;
pub mod media;
pub mod models;

use gpu::{GpuGroupSnapshot, GpuGroups};
use media::{MediaJobGate, MediaJobSnapshot};
use models::Evictor;
use std::sync::Arc;
use std::sync::OnceLock;

pub struct Arbiter {
    pub gpu: GpuGroups,
    pub media: MediaJobGate,
}

static ARBITER: OnceLock<Arbiter> = OnceLock::new();

/// This process's arbiter.
pub fn arbiter() -> &'static Arbiter {
    ARBITER.get_or_init(|| {
        let slots = media::configured_slot_count();
        tracing::info!(slots, "media pool: convert(image) > convert(media) > thumbnail > preview > index");
        Arbiter { gpu: GpuGroups::default(), media: MediaJobGate::new(slots) }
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

    /// The one who unloads models when another needs the room, given once by
    /// the owner of the arbiter ([`models::Evictor`]).
    pub fn set_evictor(&self, evictor: Arc<dyn Evictor>) {
        self.gpu.set_evictor(evictor);
    }
}

/// The group of this machine's own GPU: the group of the AI services on the
/// loopback, or, with none here (they run on an AI node), a group of its
/// own that only this machine's users (the upscaler, NVENC) share.
///
/// An embedding row is the one that may run on the CPU (its service is told so
/// by its own setting, which the table does not hold) and sits in a group of its
/// own then, so the group is taken from a row of another service when there is
/// one: the GPU's budget is not given to a CPU row's group
/// (embedding-not-resident-2026-11-15.md).
pub fn local_group(endpoints: &[crate::config::AiEndpoint]) -> String {
    let on_loopback = || endpoints.iter().filter(|endpoint| crate::loopback::is_loopback_url(&endpoint.url));
    on_loopback()
        .find(|endpoint| crate::ai_services::family_of(&endpoint.service) != Some(crate::ai_services::Family::Embedding))
        .or_else(|| on_loopback().next())
        .map(|endpoint| endpoint.group.clone())
        .unwrap_or_else(|| LOCAL_GROUP.to_string())
}

/// [`local_group`] when no AI service runs on this machine.
pub const LOCAL_GROUP: &str = "local";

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

    /// An embedding row may run on the CPU, in a group of its own: the machine's GPU
    /// group is that of a row of another service, whichever row comes first.
    #[test]
    fn the_local_group_is_not_taken_from_an_embedding_row_when_another_service_is_here() {
        use crate::config::AiEndpoint;
        let cpu = AiEndpoint::new("embedding", "http://127.0.0.1:6900", "cpu");
        let gpu = AiEndpoint::new("ollama", "http://127.0.0.1:11434", "gpu1");
        assert_eq!(local_group(&[cpu.clone(), gpu]), "gpu1");
        assert_eq!(local_group(&[cpu]), "cpu", "an embedding row alone is the machine's");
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
             // run `AI_ROUTER_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.\n\n",
        );
        for declaration in [
            gpu::LeaseClass::decl(&cfg),
            models::ModelSnapshot::decl(&cfg),
            GpuGroupSnapshot::decl(&cfg),
            media::MediaClassSnapshot::decl(&cfg),
            MediaJobSnapshot::decl(&cfg),
            ArbiterSnapshot::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        let out = out.trim_end().to_string() + "\n";
        crate::source_scan::settle_generated(crate::source_scan::GeneratedHome::AiTypes, "arbiter.generated.ts", &out);
    }
}
