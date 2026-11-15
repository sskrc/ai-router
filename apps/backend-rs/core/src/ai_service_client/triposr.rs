//! TripoSR's own API (`triposr`, new-backends-2026-11-15.md section 1 (c)):
//! `GET /status`, `POST /generate` (one request held open until the mesh is
//! made), `POST /unload`. A mesh from one picture, for the kind `mesh-gen`; the
//! job of `kind: "mesh"` wraps the held request (`router::mesh_job`).
//!
//! **A skeleton**: step M1 writes the bodies, and adds `generate`. What M1 fills:
//!
//! - [`Triposr::state`]: `GET /status`; `model_on_gpu` is `loaded`, and
//!   `vram_reserved_mb` (in MiB) is `vram_bytes` while it is (a guess from the
//!   name: to be checked on a real engine).
//! - [`Triposr::unload`]: `POST /unload` (no `full`: the model goes to RAM);
//!   the answer comes when an inference in flight is over.
//! - `generate`: the multipart request, the mesh read up to its limit and its form
//!   checked (glb: `glTF`, version 2, the header's length; obj: no NUL, UTF-8).
//!   A 507 is `out_of_memory`.
//!
//! The values below are the engine's documented bounds, which it does not answer
//! (`GET /v1/engines` is made from them, `MeshEngines`).

use super::own_api::{EngineState, NOT_YET};
use crate::http::RowServer;
use std::time::Duration;

/// The formats the engine makes.
pub const FORMATS: [&str; 2] = ["glb", "obj"];
/// The finest marching-cubes grid it takes, and the coarsest, and its default.
pub const MC_RESOLUTION_MIN: u32 = 32;
pub const MC_RESOLUTION_MAX: u32 = 320;
pub const MC_RESOLUTION_DEFAULT: u32 = 256;

/// TripoSR at a row's URL.
#[derive(Debug, Clone)]
pub struct Triposr {
    server: RowServer,
}

impl Triposr {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    /// How it is: whether its model is on the device and what that takes.
    pub async fn state(&self, _timeout: Duration) -> Result<EngineState, String> {
        Err(NOT_YET.to_string())
    }

    /// Let the model go (to RAM).
    pub async fn unload(&self, _timeout: Duration) -> Result<(), String> {
        Err(NOT_YET.to_string())
    }
}
