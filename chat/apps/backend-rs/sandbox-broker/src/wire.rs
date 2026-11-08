//! What the chat server and the broker say on the broker's socket.
//!
//! One connection is one question. The client sends a frame (its length in 4
//! bytes, little-endian, then a [`Request`] in JSON) and, for a run, the bytes
//! the frame announced right after it: the code, then each input in order. The
//! broker answers with a frame of a [`Reply`] and, for a run, the bytes it
//! announces: the end of stdout, the end of stderr, then each output in order.
//! It closes the connection once the run's container is gone.
//!
//! A client that is done waiting shuts its side (or goes away): the broker
//! stops the container then, removes it, and only then closes. A client that
//! holds a place of its own until the broker closes (`client::run`) gives it
//! back only once the container is gone.
//!
//! Everything a request can say is here, and none of it is an image, a flag, a
//! mount or a path: the broker runs [`IMAGE`] with its own restrictions, and the
//! names of the inputs are file names it checks ([`plain_name`]).

use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The image every run is a container of: the chat's own
/// (`chat/deploy/code-sandbox`), by the name its installer builds it under. Not
/// the request's, and not the configuration's.
pub const IMAGE: &str = "ai-chat-code-sandbox:1";

/// The container runtime of every run: gVisor's, as `runsc install` names it in
/// docker's `daemon.json` (gvisor-in-lxd-2026-11-07.md). docker refuses a run
/// whose runtime it does not know, so a machine without it runs nothing (no
/// fallback to the default runtime).
pub const RUNTIME: &str = "runsc";

/// The argument docker must give [`RUNTIME`] (`runsc install -- --oci-seccomp`):
/// gVisor then holds the code to docker's seccomp profile too. Without it the
/// profile is not applied inside the sandbox, and the code makes a user
/// namespace of its own and mounts in it (tmpfs, proc), contained by gVisor's
/// kernel but with one guard less (chat-product-split-k2-2026-11-08.md). The
/// broker answers that no run can start where docker does not give it
/// (`docker::runtime_problem`).
pub const RUNTIME_ARGUMENT: &str = "--oci-seccomp";

/// The label every run's container carries, so that the broker finds the ones
/// it did not remove (it went down, or `docker rm` failed) and removes them
/// later (security-review-2026-10-07.md SC-49).
///
/// It and [`RUN_PREFIX`] are the chat's own: the sweeps go by them, and a sweep
/// that went by the names of another program's sandbox on the same machine
/// (AI-Router's frozen copy of the harness, RAG-System's before it) would remove
/// that program's running containers and unmount their workspaces
/// (chat-product-split-g5-2026-11-08.md; the harness's `guards.rs` holds them
/// apart).
pub const CONTAINER_LABEL: &str = "ai-chat.run-code=1";

/// What the name of a run's container and of its run directory
/// (`<runs_dir>/ai-chat-code-<run_id>`) start with: the sweeps remove only
/// containers and run directories of this prefix.
pub const RUN_PREFIX: &str = "ai-chat-code-";

/// What a broker's runs go by: the label of their containers, and what the names
/// of their containers and run directories start with. The sweeps look at these
/// alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names {
    pub label: &'static str,
    pub prefix: &'static str,
}

/// The names of the runs of the chat (the broker's, [`CONTAINER_LABEL`] and [`RUN_PREFIX`]).
pub const RUNS: Names = Names { label: CONTAINER_LABEL, prefix: RUN_PREFIX };

/// The names of the runs of the tests' own brokers: apart from [`RUNS`] (another
/// key of the label, a prefix that is not a start of the chat's and does not
/// start with it), so that the tests run as root on a machine whose broker is
/// running neither remove its containers nor have theirs removed by it.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_RUNS: Names = Names { label: "ai-chat-test.run-code=1", prefix: "ai-chat-test-code-" };

/// Where the broker listens unless its socket unit says otherwise
/// (`chat/deploy/sandbox-broker`), and where the chat server asks
/// (`[harness.sandbox] broker`).
pub const DEFAULT_SOCKET: &str = "/run/ai-chat-sandbox-broker.sock";

/// The one directory the run sees: its code, its inputs and its results.
pub const WORKSPACE: &str = "/workspace";
pub const ENTRYPOINT: &str = "__main__.py";

/// The longest frame: a request is a few hundred bytes, a reply's header a few
/// thousand. The bytes after a frame are not in it.
pub const MAX_FRAME: u32 = 64 * 1024;

/// The most code a request may carry.
pub const MAX_CODE_BYTES: u64 = 1024 * 1024;

/// The most input files a request may carry.
pub const MAX_INPUTS: usize = 64;

/// The longest name of an input or an output.
pub const MAX_NAME_BYTES: usize = 128;

/// What is kept of each stream of a run: its end, enough bytes for the 8,000
/// characters of any width the harness shows the model (`clamp_stream`).
pub const STREAM_TAIL_BYTES: u64 = 8_000 * 4;

/// What a client asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Whether a run can start on this machine now ([`Status`]). A variant with
    /// fields (none), so that a word after the tag is refused as it is for a run
    /// (a unit variant takes whatever follows).
    Status {},
    /// Run code: the code's bytes and the inputs' follow the frame.
    Run(RunRequest),
}

/// A run, as a client asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunRequest {
    pub limits: Limits,
    /// How many bytes of code follow the frame.
    pub code_bytes: u64,
    /// The input files, in the order their bytes follow the code's.
    pub inputs: Vec<Part>,
}

/// A file named and sized in a frame, its bytes after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub bytes: u64,
}

/// What one run may take. The broker refuses a run that asks past its own
/// maxima, or for nothing (a zero where a run needs room).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// The wall clock, after which the container is stopped.
    pub timeout_seconds: u64,
    pub memory_mb: u64,
    /// CPUs, in thousandths (1,000 is one CPU).
    pub cpu_millis: u64,
    /// The tasks (processes and threads) the code may have at once.
    pub pids: u64,
    /// The size of the container's `/tmp`.
    pub tmpfs_mb: u64,
    /// What the run may write into its workspace, besides its code and inputs.
    pub workspace_mb: u64,
    /// The most files that come back, and their bytes in all.
    pub output_files: u64,
    pub output_bytes: u64,
}

/// How the broker answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Status(Status),
    /// The run ended: the streams' ends and the outputs' bytes follow the frame.
    Ran(Ran),
    /// Nothing was run, for this reason.
    Refused { reason: String },
}

/// Whether a run can start: docker answers, knows gVisor's runtime, and has the
/// image. `problem` says what is missing when one is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub ready: bool,
    #[serde(default)]
    pub problem: Option<String>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ran {
    /// The exit status of the run (`None`: stopped at its timeout).
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stdout: Tail,
    pub stderr: Tail,
    /// The files the run left, in the order their bytes follow the streams'.
    pub outputs: Vec<Part>,
    /// Files left that did not fit under the limits, or were no plain files.
    pub dropped_outputs: u64,
    pub duration_ms: u64,
}

/// The end of a stream as it follows the frame: how many bytes, and whether
/// anything before them was thrown away.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tail {
    pub bytes: u64,
    pub dropped: bool,
}

/// A name that is safe to use as a file name in the workspace: the last part of
/// `raw`, not empty, not a dotfile, no control character, at most
/// [`MAX_NAME_BYTES`]. The code in the container chose the outputs' names, so
/// they are untrusted.
///
/// `file_name` is what removes the separators and any `..`. Non-ASCII stays:
/// half the files the chat sees are named in Japanese, and an ASCII-only rule
/// would silently drop `売上.png` and leave the user with a run that "worked"
/// and made nothing.
pub fn safe_file_name(raw: &str) -> Option<String> {
    let name = Path::new(raw).file_name()?.to_str()?;
    if name.is_empty() || name.starts_with('.') || name.len() > MAX_NAME_BYTES {
        return None;
    }
    if name.chars().any(|ch| ch.is_control()) {
        return None;
    }
    Some(name.to_string())
}

/// Whether `name` may be an input's name as it is: already a [`safe_file_name`]
/// (nothing of it would be cut away) and not the code's own file.
pub fn plain_name(name: &str) -> bool {
    safe_file_name(name).as_deref() == Some(name) && name != ENTRYPOINT
}

/// Write `value` as a frame.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, value: &impl Serialize) -> std::io::Result<()> {
    let body = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    if body.len() > MAX_FRAME as usize {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("a frame of {} bytes, past {MAX_FRAME}", body.len())));
    }
    let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
    bytes.extend(body);
    writer.write_all(&bytes).await?;
    writer.flush().await
}

/// Read one frame of a `T`: at most [`MAX_FRAME`] bytes, read only once its
/// length is seen to be within that.
pub async fn read_frame<R: AsyncRead + Unpin, T: for<'a> Deserialize<'a>>(reader: &mut R) -> std::io::Result<T> {
    let mut length = [0u8; 4];
    reader.read_exact(&mut length).await?;
    let length = u32::from_le_bytes(length);
    if length > MAX_FRAME {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("a frame of {length} bytes, past {MAX_FRAME}")));
    }
    let mut body = vec![0u8; length as usize];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Read exactly `count` bytes, which the frame before them announced and the
/// reader has already held to its bounds.
pub async fn read_bytes<R: AsyncRead + Unpin>(reader: &mut R, count: u64) -> std::io::Result<Vec<u8>> {
    let count = usize::try_from(count).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "a length past this machine's"))?;
    let mut bytes = vec![0u8; count];
    reader.read_exact(&mut bytes).await?;
    Ok(bytes)
}
