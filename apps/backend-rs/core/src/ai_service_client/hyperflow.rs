//! HyperFlow H3 Flash's own API (`hyperflow`, new-backends-2026-11-15.md
//! section 1 (d)): `POST /api/jobs`, `GET /api/jobs/<id>`,
//! `POST /api/jobs/<id>/cancel`, `GET /api/status`, `POST /api/offload`, and
//! the `/out/<id>.webm` of a finished job. A video with its sound for the kind
//! `video-gen`; the job of `kind: "video"` follows the engine's job
//! (`router::video_job`).
//!
//! **A skeleton**: step V1 writes the bodies, and adds the job's calls (start,
//! follow, cancel, fetch the output by a path it checks, find a job whose
//! start was lost). What V1 fills:
//!
//! - [`Hyperflow::state`]: `GET /api/status`; the model is not resident (one
//!   `sd-cli` per job), so `loaded` follows a job running and there is no
//!   `vram_bytes`.
//! - [`Hyperflow::unload`]: `POST /api/offload {"target": "gpu", "force": false}`
//!   (a 409 for a running job is no failure; `ram` is never asked).
//!
//! The values below are the engine's documented lists, which it does not
//! answer (`GET /v1/engines` is made from them, `VideoEngines`).

use super::own_api::{EngineState, NOT_YET};
use crate::http::RowServer;
use std::time::Duration;

/// `i2v` when a picture is given, `t2v` when not (`flf2v` and `ref` are not asked: a
/// job has one input file).
pub const MODES: [&str; 2] = ["t2v", "i2v"];
pub const STEPS: [u32; 2] = [4, 6];
pub const STEPS_DEFAULT: u32 = 4;
/// The frame counts the engine takes (17 n + 5), at [`FPS`].
pub const FRAMES: [u32; 5] = [56, 73, 90, 107, 124];
pub const FRAMES_DEFAULT: u32 = 56;
pub const FPS: u32 = 24;
pub const RESOLUTIONS: [&str; 5] = ["640x352", "704x384", "864x480", "1056x576", "1344x768"];
pub const RESOLUTION_DEFAULT: &str = "864x480";
/// The longest prompt it takes, in characters.
pub const PROMPT_MAX_CHARS: usize = 2000;

/// The frame counts a clip of at most `seconds` may have: the engine's, cut to
/// the row's `max_duration` (`AiEndpoint::video_seconds_limit`).
pub fn frames_within(seconds: u32) -> Vec<u32> {
    FRAMES.iter().copied().filter(|frames| u64::from(*frames) <= u64::from(seconds) * u64::from(FPS)).collect()
}

/// HyperFlow at a row's URL.
#[derive(Debug, Clone)]
pub struct Hyperflow {
    server: RowServer,
}

impl Hyperflow {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    /// How it is: whether a job runs.
    pub async fn state(&self, _timeout: Duration) -> Result<EngineState, String> {
        Err(NOT_YET.to_string())
    }

    /// Let the device go (`POST /api/offload`, the GPU only, not forced).
    pub async fn unload(&self, _timeout: Duration) -> Result<(), String> {
        Err(NOT_YET.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frames are cut by the row's longest clip: every one by default, none above the limit.
    #[test]
    fn the_frames_are_cut_by_the_longest_clip() {
        assert_eq!(frames_within(crate::config::DEFAULT_MAX_VIDEO_SECONDS), FRAMES);
        assert_eq!(frames_within(5), [56, 73, 90, 107], "124 frames last 5.2 seconds");
        assert_eq!(frames_within(3), [56], "73 frames last 3.04 seconds");
        assert_eq!(frames_within(4), [56, 73, 90]);
        assert!(frames_within(2).is_empty());
        assert!(FRAMES.iter().all(|frames| (frames - 5) % 17 == 0), "17 n + 5");
        assert!(STEPS.contains(&STEPS_DEFAULT) && FRAMES.contains(&FRAMES_DEFAULT) && RESOLUTIONS.contains(&RESOLUTION_DEFAULT));
    }
}
