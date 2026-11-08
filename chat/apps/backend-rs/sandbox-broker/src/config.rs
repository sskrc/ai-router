//! The broker's configuration file (`/etc/ai-chat/sandbox-broker.toml`, root's):
//! who may ask, where the runs' directories go, how many containers run at once,
//! how often what was left is swept, and the most one run may take. It reads no
//! environment variable.
//!
//! ```toml
//! clients = ["ai-chat"]            # the users whose processes may ask (SO_PEERCRED): the chat server's
//! runs_dir = "/run/ai-chat-sandbox" # root's, 0700 (the unit's RuntimeDirectory)
//! concurrent = 2                   # containers at once on this machine
//! sweep_seconds = 300              # how often the containers and run directories no run holds are removed
//!
//! [max]                            # what one run may ask at most (the defaults below)
//! timeout_seconds = 600
//! memory_mb = 2048
//! cpus = "2.0"
//! pids = 256
//! tmpfs_mb = 256
//! workspace_mb = 1024
//! output_files = 32
//! output_bytes = 67108864
//! input_bytes = 67108864
//! ```
//!
//! A key the file does not know is an error, and so is a value out of its range:
//! the broker does not start on a file it reads otherwise than it was meant.

use crate::wire::{Limits, RunRequest, MAX_CODE_BYTES, MAX_INPUTS};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Where the file is looked for when the command line does not say.
pub const DEFAULT_PATH: &str = "/etc/ai-chat/sandbox-broker.toml";

/// The least a run may ask of each: below these nothing runs (gVisor's kernel
/// and Python start with a few tasks and a few dozen MiB).
pub const LEAST_MEMORY_MB: u64 = 64;
pub const LEAST_PIDS: u64 = 16;
pub const LEAST_CPU_MILLIS: u64 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The users (by name) whose processes may ask: the chat server's.
    pub clients: Vec<String>,
    /// Where the runs' directories go (absolute; the unit makes it root's, 0700).
    #[serde(default = "Config::default_runs_dir")]
    pub runs_dir: PathBuf,
    /// Containers at once on this machine; as many more may wait for a place.
    #[serde(default = "Config::default_concurrent")]
    pub concurrent: usize,
    #[serde(default = "Config::default_sweep_seconds")]
    pub sweep_seconds: u64,
    #[serde(default)]
    pub max: Max,
}

/// What one run may ask at most.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Max {
    #[serde(default = "Max::default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "Max::default_memory")]
    pub memory_mb: u64,
    #[serde(default = "Max::default_cpus")]
    pub cpus: String,
    #[serde(default = "Max::default_pids")]
    pub pids: u64,
    #[serde(default = "Max::default_tmpfs")]
    pub tmpfs_mb: u64,
    #[serde(default = "Max::default_workspace")]
    pub workspace_mb: u64,
    #[serde(default = "Max::default_output_files")]
    pub output_files: u64,
    #[serde(default = "Max::default_bytes")]
    pub output_bytes: u64,
    /// The inputs' bytes in all.
    #[serde(default = "Max::default_bytes")]
    pub input_bytes: u64,
}

impl Config {
    fn default_runs_dir() -> PathBuf {
        PathBuf::from("/run/ai-chat-sandbox")
    }
    fn default_concurrent() -> usize {
        2
    }
    fn default_sweep_seconds() -> u64 {
        300
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Config = toml::from_str(text).map_err(|error| error.message().to_string())?;
        if config.clients.is_empty() || config.clients.iter().any(|name| name.trim().is_empty() || name.contains('\0')) {
            return Err("clients: the users that may ask (the chat server's), one at least".to_string());
        }
        if !runs_dir_is_plain(&config.runs_dir) {
            return Err("runs_dir: a plain absolute path (no `.` or `..` part, no `,` or `:`, which docker's --volume reads, no control character)".to_string());
        }
        if !(1..=64).contains(&config.concurrent) {
            return Err("concurrent: 1 to 64".to_string());
        }
        if !(10..=3600).contains(&config.sweep_seconds) {
            return Err("sweep_seconds: 10 to 3600".to_string());
        }
        config.maxima()?;
        Ok(config)
    }

    /// `[max]` as the broker holds requests to it.
    pub fn maxima(&self) -> Result<Maxima, String> {
        let max = &self.max;
        let cpu_millis = cpu_millis(&max.cpus).ok_or_else(|| format!("max.cpus: {:?} is not a number of CPUs", max.cpus))?;
        let maxima = Maxima {
            timeout_seconds: max.timeout_seconds,
            memory_mb: max.memory_mb,
            cpu_millis,
            pids: max.pids,
            tmpfs_mb: max.tmpfs_mb,
            workspace_mb: max.workspace_mb,
            output_files: max.output_files,
            output_bytes: max.output_bytes,
            input_bytes: max.input_bytes,
        };
        if !(1..=3600).contains(&maxima.timeout_seconds) {
            return Err("max.timeout_seconds: 1 to 3600".to_string());
        }
        if maxima.memory_mb < LEAST_MEMORY_MB || maxima.pids < LEAST_PIDS || maxima.cpu_millis < LEAST_CPU_MILLIS {
            return Err(format!("max: memory_mb {LEAST_MEMORY_MB}, pids {LEAST_PIDS} and cpus 0.01 at least"));
        }
        if maxima.pids > 32_768 || maxima.tmpfs_mb == 0 || maxima.workspace_mb == 0 || maxima.output_files == 0 || maxima.output_bytes == 0 {
            return Err("max: pids up to 32768; tmpfs_mb, workspace_mb, output_files and output_bytes more than 0".to_string());
        }
        Ok(maxima)
    }

    /// The uids of `clients`, looked up now: a name that is no user stops the
    /// start (a broker that would refuse its one client is a mistake to see).
    pub fn client_uids(&self) -> Result<Vec<u32>, String> {
        self.clients.iter().map(|name| user_id(name).ok_or_else(|| format!("clients: {name:?} is no user of this machine"))).collect()
    }
}

impl Max {
    fn default_timeout() -> u64 {
        600
    }
    fn default_memory() -> u64 {
        2048
    }
    fn default_cpus() -> String {
        "2.0".to_string()
    }
    fn default_pids() -> u64 {
        256
    }
    fn default_tmpfs() -> u64 {
        256
    }
    fn default_workspace() -> u64 {
        1024
    }
    fn default_output_files() -> u64 {
        32
    }
    fn default_bytes() -> u64 {
        64 << 20
    }
}

impl Default for Max {
    fn default() -> Self {
        toml::from_str("").expect("every key has a default")
    }
}

/// The most one run may ask, as the broker holds a request to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maxima {
    pub timeout_seconds: u64,
    pub memory_mb: u64,
    pub cpu_millis: u64,
    pub pids: u64,
    pub tmpfs_mb: u64,
    pub workspace_mb: u64,
    pub output_files: u64,
    pub output_bytes: u64,
    pub input_bytes: u64,
}

impl Default for Maxima {
    fn default() -> Self {
        Config { clients: vec!["root".to_string()], runs_dir: Config::default_runs_dir(), concurrent: 2, sweep_seconds: 300, max: Max::default() }.maxima().expect("the defaults hold")
    }
}

impl Maxima {
    /// Why `request` is not run, if it is not: a limit past its maximum or below
    /// what a run needs, too much code, too many inputs or too many of their
    /// bytes, or an input's name that is not a plain file name of its own. Each
    /// says the field, so that the operator sees which number of the chat
    /// server's (`[harness.sandbox]`) is past the broker's (`[max]`).
    pub fn refusal(&self, request: &RunRequest) -> Option<String> {
        let limits: &Limits = &request.limits;
        let within = [
            ("timeout_seconds", limits.timeout_seconds, 1, self.timeout_seconds),
            ("memory_mb", limits.memory_mb, LEAST_MEMORY_MB, self.memory_mb),
            ("cpu_millis", limits.cpu_millis, LEAST_CPU_MILLIS, self.cpu_millis),
            ("pids", limits.pids, LEAST_PIDS, self.pids),
            ("tmpfs_mb", limits.tmpfs_mb, 1, self.tmpfs_mb),
            ("workspace_mb", limits.workspace_mb, 1, self.workspace_mb),
            ("output_files", limits.output_files, 0, self.output_files),
            ("output_bytes", limits.output_bytes, 0, self.output_bytes),
        ];
        for (field, asked, least, most) in within {
            if asked < least || asked > most {
                return Some(format!("{field} {asked} is not within {least} to {most} (the broker's [max])"));
            }
        }
        if request.code_bytes == 0 || request.code_bytes > MAX_CODE_BYTES {
            return Some(format!("the code is {} bytes: 1 to {MAX_CODE_BYTES}", request.code_bytes));
        }
        if request.inputs.len() > MAX_INPUTS {
            return Some(format!("{} inputs: at most {MAX_INPUTS}", request.inputs.len()));
        }
        let total = request.inputs.iter().try_fold(0u64, |sum, part| sum.checked_add(part.bytes));
        if total.is_none_or(|total| total > self.input_bytes) {
            return Some(format!("the inputs are past {} bytes in all (the broker's [max] input_bytes)", self.input_bytes));
        }
        let mut names = std::collections::HashSet::new();
        for part in &request.inputs {
            if !crate::wire::plain_name(&part.name) || !names.insert(part.name.as_str()) {
                return Some(format!("{:?} is not a plain file name of its own", part.name));
            }
        }
        None
    }
}

/// `text` as thousandths of a CPU: a plain decimal number (`"1"`, `"0.5"`) more
/// than 0 and no more than 1,024 CPUs, to the thousandth.
pub fn cpu_millis(text: &str) -> Option<u64> {
    let text = text.trim();
    let plain = !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit() || ch == '.') && text.chars().filter(|ch| *ch == '.').count() <= 1 && !text.starts_with('.') && !text.ends_with('.');
    let cpus: f64 = text.parse().ok().filter(|_| plain)?;
    let millis = (cpus * 1000.0).round();
    (1.0..=1_024_000.0).contains(&millis).then_some(millis as u64)
}

/// A path docker's `--volume` reads as one: absolute, no `.` or `..` part, no
/// `,` or `:`, no control character.
fn runs_dir_is_plain(path: &Path) -> bool {
    let text = path.to_string_lossy();
    path.is_absolute() && !text.split('/').any(|part| part == "." || part == "..") && !text.contains([',', ':']) && !text.chars().any(char::is_control)
}

/// The uid of the user `name`.
fn user_id(name: &str) -> Option<u32> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: a zeroed passwd is a valid place for getpwnam_r to write into; the
    // buffer outlives the call, and the result is read only when it points at it.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut buffer = vec![0 as libc::c_char; 16 * 1024];
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let status = libc::getpwnam_r(name.as_ptr(), &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found);
        (status == 0 && !found.is_null()).then_some(entry.pw_uid)
    }
}
