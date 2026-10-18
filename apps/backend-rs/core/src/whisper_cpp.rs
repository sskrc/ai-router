//! How whisper.cpp runs here, read from the environment in one place. The
//! index worker, the whisper service and the startup benchmark run it with
//! the same model, binaries and parameters; each used to read the variables
//! itself, with defaults written out three times (AR-39).

use crate::env::{env_optional_string, env_usize};
use crate::native_binaries::{self, NativeBinarySelection};
use std::path::{Path, PathBuf};

const DEFAULT_BIN: &str = "whisper-cli";
const DEFAULT_THREADS: usize = 4;
const DEFAULT_MAX_LEN: usize = 0;
/// whisper-server defaults to greedy sampling (beam_size = -1), which
/// collapses long Japanese audio into a repeated hallucinated phrase. This is
/// whisper-cli's default beam search.
const DEFAULT_BEAM_SIZE: usize = 5;

/// One binary to try.
#[derive(Debug, Clone)]
pub struct WhisperCandidate {
    pub bin: String,
    /// The prebuilt bundle it comes from, when it does.
    pub selection: Option<NativeBinarySelection>,
}

impl WhisperCandidate {
    pub fn display_label(&self) -> String {
        self.selection
            .as_ref()
            .map(|selection| selection.display_label())
            .unwrap_or_else(|| self.bin.clone())
    }
}

#[derive(Debug, Clone)]
pub struct WhisperCppParams {
    /// The model file. `None` (no file there): transcription is off.
    pub model: Option<String>,
    /// Binaries to try, best first: the probe-verified prebuilt bundles
    /// (CUDA/HIP, then Vulkan, then CPU), then `WHISPER_CPP_BIN`, then
    /// `whisper-cli` on the PATH.
    pub candidates: Vec<WhisperCandidate>,
    pub threads: usize,
    pub max_len: usize,
    pub beam_size: usize,
    pub no_gpu: bool,
    pub backend_state_dir: Option<PathBuf>,
}

impl WhisperCppParams {
    pub fn from_env() -> Self {
        let model = env_optional_string("WHISPER_CPP_MODEL")
            .filter(|path| Path::new(path).exists())
            .or_else(|| {
                let bundled = native_binaries::whisper_model_path();
                bundled.exists().then(|| bundled.display().to_string())
            });
        let mut candidates: Vec<WhisperCandidate> = native_binaries::resolve_whisper_candidates()
            .into_iter()
            .map(|selection| WhisperCandidate {
                bin: selection.executable_path.display().to_string(),
                selection: Some(selection),
            })
            .collect();
        if let Some(configured) = env_optional_string("WHISPER_CPP_BIN").filter(|bin| Path::new(bin).is_file()) {
            if !candidates.iter().any(|candidate| candidate.bin == configured) {
                candidates.push(WhisperCandidate { bin: configured, selection: None });
            }
        }
        if candidates.is_empty() {
            candidates.push(WhisperCandidate { bin: DEFAULT_BIN.to_string(), selection: None });
        }
        Self {
            model,
            candidates,
            threads: env_usize("WHISPER_CPP_THREADS", DEFAULT_THREADS),
            max_len: env_usize("WHISPER_CPP_MAX_LEN", DEFAULT_MAX_LEN),
            beam_size: env_usize("WHISPER_CPP_BEAM_SIZE", DEFAULT_BEAM_SIZE),
            no_gpu: native_binaries::whisper_force_cpu(),
            backend_state_dir: crate::backend_runtime::state_dir_from_env(
                "WHISPER_CPP_BACKEND_STATE_DIR"
            ),
        }
    }
}
