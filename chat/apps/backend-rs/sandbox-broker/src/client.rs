//! The chat server's side of the broker's socket: ask whether a run can start
//! ([`status`]), and run code ([`run`]). The chat server reaches the containers
//! through nothing else (the harness's `guards.rs` holds docker out of every
//! crate of the chat but this one).

use crate::wire::{read_bytes, read_frame, write_frame, Limits, Ran, Reply, Request, RunRequest, Status, STREAM_TAIL_BYTES};
use std::any::Any;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// How long a question of [`status`] waits for its answer.
pub const STATUS_WAIT: Duration = Duration::from_secs(10);

/// What came back of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stdout: Vec<u8>,
    pub stdout_dropped: bool,
    pub stderr: Vec<u8>,
    pub stderr_dropped: bool,
    /// The files the run left: their names as the broker checked them, and their bytes.
    pub outputs: Vec<(String, Vec<u8>)>,
    pub dropped_outputs: u64,
    pub duration_ms: u64,
}

/// Whether a run can start on this machine, as the broker at `socket` says.
/// `Err`: the broker is not there or did not answer, in words for the log.
pub async fn status(socket: &Path) -> Result<Status, String> {
    let ask = async {
        let mut stream = UnixStream::connect(socket).await.map_err(|error| format!("the sandbox broker's socket {}: {error}", socket.display()))?;
        write_frame(&mut stream, &Request::Status {}).await.map_err(|error| format!("asking the sandbox broker: {error}"))?;
        match read_frame::<_, Reply>(&mut stream).await.map_err(|error| format!("the sandbox broker's answer: {error}"))? {
            Reply::Status(status) => Ok(status),
            Reply::Refused { reason } => Err(format!("the sandbox broker refused: {reason}")),
            Reply::Ran(_) => Err("the sandbox broker answered a run to a question of its status".to_string()),
        }
    };
    tokio::time::timeout(STATUS_WAIT, ask).await.unwrap_or_else(|_| Err(format!("the sandbox broker did not answer in {} seconds", STATUS_WAIT.as_secs())))
}

/// Run `code` with `inputs` (their bytes, in the order of `request.inputs`) as
/// `request` says, through the broker at `socket`.
///
/// `hold` (the caller's place among the runs) is given back only once the broker
/// has closed the connection, which it does once the container is gone. A run
/// the caller stops waiting for (the future is dropped: the user stopped the
/// turn) shuts this side of the connection; the broker stops the container then,
/// and `hold` goes when the broker closes. Giving it back at once would let
/// stopped runs pile up past the caller's cap while their containers are still
/// being removed (security-review-2026-10-06.md SR-27).
///
/// `Err` is in words for the model: what the broker said, or that it is not there.
pub async fn run(socket: &Path, request: &RunRequest, code: &[u8], inputs: &[&[u8]], hold: Box<dyn Any + Send>) -> Result<Outcome, String> {
    if request.code_bytes != code.len() as u64 || request.inputs.len() != inputs.len() || request.inputs.iter().zip(inputs).any(|(part, bytes)| part.bytes != bytes.len() as u64) {
        return Err("the request does not say the lengths of what it carries".to_string());
    }
    let stream = UnixStream::connect(socket).await.map_err(|error| format!("コードを動かす仲立ち ({}) に繋がりません: {error}", socket.display()))?;
    let mut held = Held { stream: Some(stream), hold: Some(hold) };
    let stream = held.stream.as_mut().expect("just put");
    let outcome = exchange(stream, request, code, inputs).await;
    // The broker has closed, or the exchange failed: nothing is left to wait for.
    held.stream = None;
    held.hold = None;
    outcome
}

/// The connection of a run and what the caller holds until the broker closes it.
struct Held {
    stream: Option<UnixStream>,
    hold: Option<Box<dyn Any + Send>>,
}

impl Drop for Held {
    /// The run was abandoned midway: shut this side, so the broker stops the
    /// container, and read to the end of what it sends, which comes once the
    /// container is gone; only then does `hold` go.
    fn drop(&mut self) {
        let (Some(mut stream), hold) = (self.stream.take(), self.hold.take()) else { return };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = stream.shutdown().await;
                let mut sink = [0u8; 4096];
                while matches!(stream.read(&mut sink).await, Ok(read) if read > 0) {}
                drop(hold);
            });
        }
        // No runtime: the process is going down, and the connection with it, which the broker sees.
    }
}

/// Send the request and read the reply.
async fn exchange(stream: &mut UnixStream, request: &RunRequest, code: &[u8], inputs: &[&[u8]]) -> Result<Outcome, String> {
    let sent = async {
        write_frame(stream, &Request::Run(request.clone())).await?;
        stream.write_all(code).await?;
        for input in inputs {
            stream.write_all(input).await?;
        }
        stream.flush().await
    }
    .await;
    // A broker that refused before it read all of it (its maxima, its queue) closed
    // with its answer sent: the answer is read whatever the sending came to.
    let reply = read_frame::<_, Reply>(stream).await;
    let ran = match (reply, sent) {
        (Ok(Reply::Ran(ran)), Ok(())) => ran,
        (Ok(Reply::Refused { reason }), _) => return Err(format!("コードを動かせませんでした (仲立ちが断りました): {reason}")),
        (Ok(Reply::Ran(_)), Err(error)) => return Err(format!("仲立ちに実行を渡しきれませんでした: {error}")),
        (Ok(Reply::Status(_)), _) => return Err("仲立ちの答えが実行の答えではありません".to_string()),
        (Err(error), Ok(())) | (Err(_), Err(error)) => return Err(format!("仲立ちとのやり取りが途中で切れました: {error}")),
    };
    read_ran(stream, ran, &request.limits).await.map_err(|error| format!("仲立ちの答えを読めません: {error}"))
}

/// The bytes after a [`Reply::Ran`], held to what the request allowed.
async fn read_ran(stream: &mut UnixStream, ran: Ran, limits: &Limits) -> std::io::Result<Outcome> {
    let invalid = |what: String| std::io::Error::new(std::io::ErrorKind::InvalidData, what);
    if ran.stdout.bytes > STREAM_TAIL_BYTES || ran.stderr.bytes > STREAM_TAIL_BYTES {
        return Err(invalid("a stream's end past what is kept".to_string()));
    }
    let total = ran.outputs.iter().try_fold(0u64, |sum, part| sum.checked_add(part.bytes)).unwrap_or(u64::MAX);
    if ran.outputs.len() as u64 > limits.output_files || total > limits.output_bytes {
        return Err(invalid(format!("{} outputs of {total} bytes, past the run's limits", ran.outputs.len())));
    }
    if ran.outputs.iter().any(|part| crate::wire::safe_file_name(&part.name).as_deref() != Some(part.name.as_str())) {
        return Err(invalid("an output's name is not a plain file name".to_string()));
    }
    let stdout = read_bytes(stream, ran.stdout.bytes).await?;
    let stderr = read_bytes(stream, ran.stderr.bytes).await?;
    let mut outputs = Vec::with_capacity(ran.outputs.len());
    for part in ran.outputs {
        let bytes = read_bytes(stream, part.bytes).await?;
        outputs.push((part.name, bytes));
    }
    Ok(Outcome {
        exit_code: ran.exit_code,
        timed_out: ran.timed_out,
        stdout,
        stdout_dropped: ran.stdout.dropped,
        stderr,
        stderr_dropped: ran.stderr.dropped,
        outputs,
        dropped_outputs: ran.dropped_outputs,
        duration_ms: ran.duration_ms,
    })
}
