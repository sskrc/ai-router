//! The converter broker: how a process that is not root runs a converter as
//! somebody else (security-review-2026-10-07.md SC-18,
//! index-worker-converter-broker-2026-10-09.md).
//!
//! The index worker (rag-index) and the Whisper service (rag-ai) are not
//! root, so `common::converter` had nobody to make their converters: ffmpeg,
//! ffprobe, pdftotext and soffice ran as the worker itself, with its HOME and
//! its scratch directory, and one that a crafted file took over stayed there
//! for the documents indexed after it. Giving the worker CAP_SETUID would let
//! it become root as well. So the uid comes from systemd:
//! `rag-convert.socket` (`Accept=yes`) starts one `rag-convert@.service` per
//! connection, as a dynamic user (`DynamicUser=yes`) in a PID namespace of
//! its own, with no network, a /tmp of its own, the data directory out of
//! sight and nothing it can write that outlives it, and takes all of it away
//! (with whatever the converter left running) when the run ends.
//! That unit runs `rag_convert_run`, which is [`serve`].
//!
//! One connection is one run:
//!
//! 1. The client sends a [`Request`] (its length, then JSON) and its
//!    descriptors (`SCM_RIGHTS`): the write ends of two pipes for stdout and
//!    stderr, stdin if there is one, the files to copy into the run's
//!    directory, and the ones the converter gets under the numbers in
//!    [`Request::fds`].
//! 2. [`serve`] checks the peer (`SO_PEERCRED`, against the users it was
//!    given), the program ([`PROGRAMS`]) and the rest, starts it, and kills
//!    its process group if the client hangs up.
//! 3. The [`Reply`] carries the wait status. The client reads the pipes
//!    itself, with the caps and the time limit of a run of its own
//!    (`common::process`): [`Job::run`], which `Converter` uses.

use crate::process::RunError;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

// Where rag-convert.socket listens, and the group that may connect to it
// (SocketGroup=, mode 0660: open to every local user, it let any of them hold
// the broker's 32 connections and stop every other user's conversions,
// security-review-2026-10-10.md SD-16): setup/constants.json's.

/// The programs a run may start, by name, on the converters' `PATH`: what
/// the index worker and the Whisper service run on a file.
pub const PROGRAMS: &[&str] = &["ffmpeg", "ffprobe", "pdftotext", "soffice", "libreoffice"];

/// The number the first handed-over descriptor gets in the converter, and
/// how many there may be: above every descriptor the broker holds when it
/// starts the converter.
pub const FIRST_FD: RawFd = 100;
pub const MAX_FDS: usize = 16;
const MAX_COPIES: usize = 4;
const MAX_FRAME: usize = 1 << 20;
const MAX_ARGS: usize = 4096;
const MAX_ENV: usize = 128;

/// How long, in all, the broker waits for the whole request once connected.
/// A client that is ours sends it in one go; one that sends a byte now and
/// then (each read was given 30 seconds, so a run was held for as long as it
/// liked) is cut at this.
const REQUEST_WAIT: Duration = Duration::from_secs(5);

/// One run, as the client asks for it.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub program: String,
    pub args: Vec<String>,
    /// Added to the converter's environment (`PATH`, `HOME`, `TMPDIR` are
    /// the broker's).
    pub env: Vec<(String, String)>,
    /// Whether a descriptor for stdin follows the two pipes.
    pub stdin: bool,
    /// Names in the run's directory, one descriptor each, copied there
    /// before the start, for a tool that takes only a path.
    pub copies: Vec<String>,
    /// The numbers the remaining descriptors get in the converter, in order.
    pub fds: Vec<RawFd>,
    /// `RLIMIT_AS`, for a tool with no GPU driver to map more (SC-17).
    pub address_space: Option<u64>,
}

/// How a run ended, as the broker tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The converter ended with this wait status.
    Exited { status: i32 },
    /// Nothing was started, for this reason.
    Refused { reason: String },
}

fn check_os(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// `value` as a frame: its length (4 bytes, little-endian), then its JSON.
fn frame(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(value).map_err(io::Error::other)?;
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} bytes, past the {MAX_FRAME} a frame may hold", body.len())));
    }
    let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
    bytes.extend(body);
    Ok(bytes)
}

/// A frame complete at the start of `bytes`, if there is one.
fn parse_frame<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> io::Result<Option<T>> {
    let Some(length) = bytes.get(..4) else { return Ok(None) };
    let length = u32::from_le_bytes(length.try_into().unwrap_or_default()) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a frame past its limit"));
    }
    let Some(body) = bytes.get(4..4 + length) else { return Ok(None) };
    serde_json::from_slice(body).map(Some).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Send `bytes` on `socket` with `fds` attached to the first of them.
fn send_with_fds(socket: &UnixStream, bytes: &[u8], fds: &[RawFd]) -> io::Result<()> {
    let payload = std::mem::size_of_val(fds);
    // SAFETY: arithmetic only.
    let space = unsafe { libc::CMSG_SPACE(payload as u32) } as usize;
    // u64s, for the alignment a cmsghdr needs.
    let mut control = vec![0u64; space.div_ceil(8)];
    let mut iov = libc::iovec { iov_base: bytes.as_ptr() as *mut libc::c_void, iov_len: bytes.len() };
    // SAFETY: an all-zero msghdr is a valid empty one.
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    if !fds.is_empty() {
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = space as _;
        // SAFETY: the control buffer is `space` bytes, room for one header
        // with `payload` bytes of data, as CMSG_SPACE said.
        unsafe {
            let header = libc::CMSG_FIRSTHDR(&message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(payload as u32) as _;
            std::ptr::copy_nonoverlapping(fds.as_ptr().cast::<u8>(), libc::CMSG_DATA(header), payload);
        }
    }
    // SAFETY: the message points at buffers that live through the call.
    let sent = unsafe { libc::sendmsg(socket.as_raw_fd(), &message, libc::MSG_NOSIGNAL) };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    // The rest, if the first send took only part.
    let mut rest = socket;
    rest.write_all(&bytes[sent as usize..])
}

/// Read exactly `buffer` from `socket` by `deadline`: the time left is the
/// timeout of each read, so a peer that sends a byte at a time is cut at the
/// deadline, not given a fresh timeout with each byte.
fn read_exact_by(socket: &UnixStream, buffer: &mut [u8], deadline: Instant) -> io::Result<()> {
    let mut done = 0;
    let mut reader = socket;
    while done < buffer.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the request did not arrive in time"));
        }
        socket.set_read_timeout(Some(left))?;
        match reader.read(&mut buffer[done..]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(read) => done += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "the request did not arrive in time"));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// One frame from `socket`, with the descriptors sent along with it (at most
/// `max_fds`: more is an error, and the ones that came are closed), all of it
/// by `deadline`.
fn recv_with_fds(socket: &UnixStream, max_fds: usize, deadline: Instant) -> io::Result<(Vec<u8>, Vec<OwnedFd>)> {
    let mut length = [0u8; 4];
    // SAFETY: arithmetic only.
    let space = unsafe { libc::CMSG_SPACE((max_fds * std::mem::size_of::<RawFd>()) as u32) } as usize;
    let mut control = vec![0u64; space.div_ceil(8)];
    let mut iov = libc::iovec { iov_base: length.as_mut_ptr().cast(), iov_len: length.len() };
    // SAFETY: as in send_with_fds.
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = space as _;
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "the request did not arrive in time"));
    }
    socket.set_read_timeout(Some(left))?;
    // SAFETY: the message points at buffers that live through the call.
    let read = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut message, libc::MSG_CMSG_CLOEXEC) };
    if read < 0 {
        let error = io::Error::last_os_error();
        return Err(if error.kind() == io::ErrorKind::WouldBlock {
            io::Error::new(io::ErrorKind::TimedOut, "the request did not arrive in time")
        } else {
            error
        });
    }
    let mut fds = Vec::new();
    // SAFETY: the headers are walked as the kernel wrote them, within
    // msg_controllen; each descriptor is new to this process and owned here.
    unsafe {
        let mut header = libc::CMSG_FIRSTHDR(&message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let bytes = (*header).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                let data = libc::CMSG_DATA(header).cast::<RawFd>();
                for index in 0..bytes / std::mem::size_of::<RawFd>() {
                    fds.push(OwnedFd::from_raw_fd(std::ptr::read_unaligned(data.add(index))));
                }
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
    }
    if message.msg_flags & libc::MSG_CTRUNC != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("more than {max_fds} descriptors")));
    }
    if read == 0 {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    read_exact_by(socket, &mut length[read as usize..], deadline)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a request of {length} bytes")));
    }
    let mut body = vec![0u8; length];
    read_exact_by(socket, &mut body, deadline)?;
    Ok((body, fds))
}

/// The uid of the process at the other end of `socket`.
fn peer_uid(socket: &UnixStream) -> io::Result<u32> {
    // SAFETY: a zeroed ucred is valid, and getsockopt writes at most `size`.
    let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    check_os(unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut size,
        )
    })?;
    Ok(credentials.uid)
}

/// Whether the broker starts `program`.
fn allowed_program(program: &str) -> bool {
    // The tests start a shell to see what the converter got.
    PROGRAMS.contains(&program) || (cfg!(test) && program == "sh")
}

/// A name for a file right in the run's directory.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && name != "." && name != ".." && !name.contains(['/', '\0'])
}

fn variable_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !name.starts_with("LD_")
        && !matches!(name, "PATH" | "HOME" | "TMPDIR")
}

/// Why `request`, which came with `received` descriptors, is not run.
fn refusal(request: &Request, received: usize) -> Option<String> {
    if !allowed_program(&request.program) {
        return Some(format!("{:?} is not a program the broker starts", request.program));
    }
    if request.args.len() > MAX_ARGS || request.args.iter().any(|arg| arg.contains('\0')) {
        return Some("the arguments are too many or hold a NUL".to_string());
    }
    if request.env.len() > MAX_ENV
        || request.env.iter().any(|(name, value)| !variable_name(name) || value.contains('\0'))
    {
        return Some("a variable the broker does not pass".to_string());
    }
    if request.copies.len() > MAX_COPIES || !request.copies.iter().all(|name| plain_name(name)) {
        return Some("a copy that is not a plain name".to_string());
    }
    let mut numbers = request.fds.clone();
    numbers.sort_unstable();
    numbers.dedup();
    if request.fds.len() > MAX_FDS
        || numbers.len() != request.fds.len()
        || !numbers.iter().all(|fd| (FIRST_FD..FIRST_FD + MAX_FDS as RawFd).contains(fd))
    {
        return Some("descriptor numbers out of their range".to_string());
    }
    let expected = 2 + usize::from(request.stdin) + request.copies.len() + request.fds.len();
    (received != expected).then(|| format!("{received} descriptors for a request of {expected}"))
}

/// The run's directory: the converter's HOME, TMPDIR and working directory.
/// Under the unit it is in a /tmp of the run's own, which goes with it;
/// removed here too.
struct RunDirectory(PathBuf);

impl RunDirectory {
    fn new(base: &Path) -> io::Result<RunDirectory> {
        let path = base.join(format!("rag-convert-run-{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(RunDirectory(path))
    }
}

impl Drop for RunDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `source` copied to `name` in `directory`: a regular file, at most
/// `COPY_IN_MAX_BYTES`, never over something already there.
fn copy_into(directory: &Path, name: &str, source: File) -> io::Result<()> {
    if !source.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name}: not a regular file")));
    }
    let cap = crate::converter::COPY_IN_MAX_BYTES;
    let mut target = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(directory.join(name))?;
    let copied = io::copy(&mut source.take(cap + 1), &mut target)?;
    if copied > cap {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name}: larger than {cap} bytes")));
    }
    Ok(())
}

fn set_limit(resource: libc::__rlimit_resource_t, value: libc::rlim_t) -> io::Result<()> {
    let limit = libc::rlimit { rlim_cur: value, rlim_max: value };
    // SAFETY: a valid rlimit read by the call.
    check_os(unsafe { libc::setrlimit(resource, &limit) }).map(drop)
}

/// In the child, before exec: no core dumps, the address space cap, none of
/// the broker's descriptors past stdio, each handed-over one at its number,
/// no new privileges. System calls only.
fn enter(places: &[(RawFd, RawFd)], address_space: Option<u64>) -> io::Result<()> {
    set_limit(libc::RLIMIT_CORE, 0)?;
    if let Some(bytes) = address_space {
        set_limit(libc::RLIMIT_AS, bytes as libc::rlim_t)?;
    }
    crate::converter::close_on_exec_from(3)?;
    // Out of the way of the numbers first: a descriptor already at one of
    // them would be lost to the one placed there before it was moved.
    let above = FIRST_FD + MAX_FDS as RawFd;
    for &(fd, target) in places {
        // SAFETY: fcntl and dup2 on descriptors this process holds.
        unsafe {
            let moved = check_os(libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, above))?;
            check_os(libc::dup2(moved, target))?;
        }
    }
    // SAFETY: prctl takes integers only.
    check_os(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }).map(drop)
}

/// Wait for `child`, then kill what it left in its process group; kill the
/// group at once if the client hangs up first (`None` then).
fn watch(connection: &UnixStream, child: &mut std::process::Child) -> io::Result<Option<std::process::ExitStatus>> {
    let group = child.id() as libc::pid_t;
    loop {
        if crate::process::leader_has_ended(group)? {
            // Before the reap, while the number is still the group's.
            // SAFETY: kill takes integers only.
            unsafe { libc::kill(-group, libc::SIGKILL) };
            return child.wait().map(Some);
        }
        let mut poll = libc::pollfd { fd: connection.as_raw_fd(), events: libc::POLLIN | libc::POLLRDHUP, revents: 0 };
        // SAFETY: one pollfd.
        if unsafe { libc::poll(&mut poll, 1, 100) } <= 0 {
            continue;
        }
        let mut discard = [0u8; 64];
        // SAFETY: a buffer of the length given.
        let read = unsafe { libc::recv(connection.as_raw_fd(), discard.as_mut_ptr().cast(), discard.len(), libc::MSG_DONTWAIT) };
        let gone = read == 0
            || (read < 0 && !matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted))
            || poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLRDHUP) != 0;
        if gone {
            // SAFETY: kill takes integers only.
            unsafe { libc::kill(-group, libc::SIGKILL) };
            let _ = child.wait();
            return Ok(None);
        }
    }
}

/// Why a run should not start in this process, if it should not: the units'
/// runs are kept from each other by a PID namespace of their own
/// (`PrivatePIDs=yes`, systemd 257 and up), in which the run is the first
/// process, pid 1. An older systemd logs "Unknown key name" and starts the
/// run without one, and then a converter that a crafted file took over could
/// see the other runs at the same time in `/proc`, as the same uid, and read
/// their directories (the copy of another user's document soffice was
/// given) through `/proc/<pid>/cwd` (security-review-fixes-2026-10-10.md SD-62).
pub fn isolation_problem(pid: libc::pid_t) -> Option<String> {
    (pid != 1).then(|| {
        format!(
            "this run is process {pid}, not the first of a PID namespace of its own: PrivatePIDs=yes did not take effect (it needs systemd 257 or later); a converter would see the other runs"
        )
    })
}

/// Tell the client that its run is not started, for `reason`.
pub fn refuse_run(connection: &UnixStream, reason: String) -> io::Result<()> {
    refuse(connection, reason)
}

fn send_reply(connection: &UnixStream, reply: &Reply) -> io::Result<()> {
    let mut writer = connection;
    writer.write_all(&frame(reply)?)
}

fn refuse(connection: &UnixStream, reason: String) -> io::Result<()> {
    tracing::warn!(%reason, "a converter run was refused");
    send_reply(connection, &Reply::Refused { reason })
}

/// One run on `connection`, for a peer among `clients` (uids), in a new
/// directory under `base`. Anything wrong before the start is told to the
/// client as a [`Reply::Refused`]; an error talking to it ends the run.
pub fn serve(connection: UnixStream, clients: &[u32], base: &Path) -> io::Result<()> {
    serve_within(connection, clients, base, REQUEST_WAIT)
}

/// [`serve`], with `wait` for the whole request to arrive.
fn serve_within(connection: UnixStream, clients: &[u32], base: &Path, wait: Duration) -> io::Result<()> {
    // The peer first, before a byte of the request is read: a connection
    // from anyone else is answered and let go, not given time to hold this
    // run (SD-16). Its unread request goes with the connection; the refusal
    // is already queued for it, and is read before the reset.
    let peer = peer_uid(&connection)?;
    if !clients.contains(&peer) {
        return refuse(&connection, format!("uid {peer} may not use the converter broker"));
    }
    // The whole request, all of it by one deadline.
    let (body, received) = recv_with_fds(&connection, 3 + MAX_COPIES + MAX_FDS, Instant::now() + wait)?;
    connection.set_read_timeout(None)?;
    let request: Request = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(error) => return refuse(&connection, format!("not a request: {error}")),
    };
    if let Some(reason) = refusal(&request, received.len()) {
        return refuse(&connection, reason);
    }
    let directory = match RunDirectory::new(base) {
        Ok(directory) => directory,
        Err(error) => return refuse(&connection, format!("no directory for the run: {error}")),
    };
    let mut received = received.into_iter();
    let mut next = || received.next().expect("counted by refusal");
    let (stdout, stderr) = (next(), next());
    let stdin = request.stdin.then(&mut next);
    for name in &request.copies {
        if let Err(error) = copy_into(&directory.0, name, File::from(next())) {
            return refuse(&connection, format!("could not copy {name}: {error}"));
        }
    }
    let passed: Vec<OwnedFd> = request.fds.iter().map(|_| next()).collect();
    let places: Vec<(RawFd, RawFd)> = passed.iter().map(|fd| fd.as_raw_fd()).zip(request.fds.iter().copied()).collect();

    let mut command = std::process::Command::new(&request.program);
    command
        .env_clear()
        .env("PATH", crate::converter::CONVERTER_PATH)
        .env("HOME", &directory.0)
        .env("TMPDIR", &directory.0)
        .env("LANG", "C.UTF-8")
        .envs(request.env.iter().map(|(name, value)| (name, value)))
        .args(&request.args)
        .current_dir(&directory.0)
        .stdin(stdin.map(Stdio::from).unwrap_or_else(Stdio::null))
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .process_group(0);
    let address_space = request.address_space;
    // SAFETY: `enter` makes system calls only; `places` was allocated
    // before the fork.
    unsafe {
        command.pre_exec(move || enter(&places, address_space));
    }
    let spawned = command.spawn();
    // This process's ends of the pipes and files go, so the client sees the
    // pipes end with the converter.
    drop(command);
    drop(passed);
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return refuse(&connection, format!("{} could not start: {error}", request.program)),
    };
    // What escaped its group, the unit's cgroup takes.
    match watch(&connection, &mut child)? {
        Some(status) => send_reply(&connection, &Reply::Exited { status: status.into_raw() }),
        None => Ok(()),
    }
}

/// A pipe, both ends close-on-exec.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0; 2];
    // SAFETY: pipe2 writes two descriptors into the array.
    check_os(unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) })?;
    // SAFETY: two descriptors just made, owned by nobody else.
    Ok(unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) })
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor the caller holds.
    unsafe {
        let flags = check_os(libc::fcntl(fd, libc::F_GETFL))?;
        check_os(libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK)).map(drop)
    }
}

/// Read what `fd` has now: `Ok(None)` at its end, `Ok(Some(0))` when it has
/// nothing yet.
fn read_some(fd: RawFd, chunk: &mut [u8]) -> io::Result<Option<usize>> {
    // SAFETY: a buffer of the length given.
    let read = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
    if read > 0 {
        return Ok(Some(read as usize));
    }
    if read == 0 {
        return Ok(None);
    }
    let error = io::Error::last_os_error();
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(Some(0)),
        _ => Err(error),
    }
}

/// A run to send to the broker: the request and the descriptors that go
/// with it.
#[derive(Debug, Default)]
pub struct Job {
    pub request: Request,
    pub stdin: Option<File>,
    /// One per name in [`Request::copies`].
    pub copies: Vec<File>,
    /// One per number in [`Request::fds`].
    pub passed: Vec<File>,
}

fn broker_error(socket: &Path, error: io::Error) -> RunError {
    RunError::Spawn(io::Error::new(
        error.kind(),
        format!("the converter broker ({}, rag-convert.socket, which the setup makes): {error}", socket.display()),
    ))
}

impl Job {
    /// Run it through the broker at `socket` as `common::process` runs a
    /// command of its own: stdout capped at `stdout_max`, stderr kept by its
    /// end, `input` written to stdin, killed after `limit` or once `cancel`
    /// (the read end of a pipe) reports its other end gone.
    pub fn run_blocking(
        self,
        socket: &Path,
        input: Option<Vec<u8>>,
        limit: Duration,
        stdout_max: usize,
        cancel: Option<OwnedFd>,
    ) -> Result<Output, RunError> {
        let connection = UnixStream::connect(socket).map_err(|error| broker_error(socket, error))?;
        let (out_read, out_write) = pipe().map_err(RunError::Spawn)?;
        let (err_read, err_write) = pipe().map_err(RunError::Spawn)?;
        let (stdin, writer) = match input {
            Some(bytes) => {
                let (read, write) = pipe().map_err(RunError::Spawn)?;
                (Some(read), Some((write, bytes)))
            }
            None => (self.stdin.map(OwnedFd::from), None),
        };
        let mut request = self.request;
        request.stdin = stdin.is_some();
        let mut fds = vec![out_write.as_raw_fd(), err_write.as_raw_fd()];
        fds.extend(stdin.iter().map(|fd| fd.as_raw_fd()));
        fds.extend(self.copies.iter().map(|file| file.as_raw_fd()));
        fds.extend(self.passed.iter().map(|file| file.as_raw_fd()));
        if let Err(error) = frame(&request).and_then(|bytes| send_with_fds(&connection, &bytes, &fds)) {
            return Err(refusal_on(&connection).unwrap_or_else(|| broker_error(socket, error)));
        }
        // The converter has them now; this process's copies would keep the
        // pipes from ending.
        drop((out_write, err_write, stdin, self.copies, self.passed));
        let writer = writer.map(|(write, bytes)| {
            std::thread::spawn(move || {
                let _ = File::from(write).write_all(&bytes);
            })
        });
        let result = collect(&connection, out_read, err_read, cancel, limit, stdout_max);
        // Hung up, so a run that is still going is killed.
        drop(connection);
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        result
    }

    /// [`Job::run_blocking`] on a blocking thread. Dropping the future
    /// (a caller that went away) kills the run.
    pub async fn run(self, socket: PathBuf, input: Option<Vec<u8>>, limit: Duration, stdout_max: usize) -> Result<Output, RunError> {
        let (cancel, held) = pipe().map_err(RunError::Spawn)?;
        let joined =
            tokio::task::spawn_blocking(move || self.run_blocking(&socket, input, limit, stdout_max, Some(cancel))).await;
        drop(held);
        joined.map_err(|error| RunError::Wait(io::Error::other(error)))?
    }
}

/// The refusal the broker sent before it hung up on a request it never
/// took. It answers a peer it does not serve at once, before reading
/// anything (SD-16), so a client still writing its request sees only a
/// broken pipe; the reason is in the socket.
fn refusal_on(connection: &UnixStream) -> Option<RunError> {
    use std::io::Read;
    connection.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let (mut replied, mut chunk) = (Vec::new(), [0u8; 4096]);
    loop {
        match (&*connection).read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => {
                replied.extend_from_slice(&chunk[..read]);
                match parse_frame(&replied) {
                    Ok(Some(Reply::Refused { reason })) => {
                        return Some(RunError::Spawn(io::Error::other(format!(
                            "the converter broker refused the run: {reason}"
                        ))))
                    }
                    Ok(None) => {}
                    _ => return None,
                }
            }
        }
    }
}

/// Read both pipes and the broker's reply until the run is over.
fn collect(
    connection: &UnixStream,
    out: OwnedFd,
    err: OwnedFd,
    cancel: Option<OwnedFd>,
    limit: Duration,
    stdout_max: usize,
) -> Result<Output, RunError> {
    use crate::process::{keep_tail, tail, PIPE_DRAIN_GRACE, READ_CHUNK};
    for fd in [out.as_raw_fd(), err.as_raw_fd(), connection.as_raw_fd()] {
        set_nonblocking(fd).map_err(RunError::Wait)?;
    }
    let deadline = Instant::now() + limit;
    let (mut stdout, mut stderr, mut replied) = (Vec::new(), Vec::new(), Vec::new());
    let (mut out_open, mut err_open, mut connected) = (true, true, true);
    let mut reply: Option<Reply> = None;
    let mut drained_by: Option<Instant> = None;
    let mut chunk = vec![0u8; READ_CHUNK];
    loop {
        if let Some(Reply::Refused { reason }) = &reply {
            return Err(RunError::Spawn(io::Error::other(format!("the converter broker refused the run: {reason}"))));
        }
        if reply.is_some() && !out_open && !err_open {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(RunError::TimedOut(limit));
        }
        if drained_by.is_some_and(|by| now >= by) {
            // Something outside the group still holds a pipe.
            break;
        }
        if !connected && reply.is_none() {
            return Err(RunError::Wait(io::Error::other("the converter broker ended the run without saying how")));
        }
        let mut polls = Vec::with_capacity(4);
        let watched = [
            (out_open, out.as_raw_fd()),
            (err_open, err.as_raw_fd()),
            (connected && reply.is_none(), connection.as_raw_fd()),
        ];
        for (open, fd) in watched {
            polls.push(libc::pollfd { fd: if open { fd } else { -1 }, events: libc::POLLIN, revents: 0 });
        }
        if let Some(cancel) = &cancel {
            polls.push(libc::pollfd { fd: cancel.as_raw_fd(), events: libc::POLLIN, revents: 0 });
        }
        let until = drained_by.map_or(deadline, |by| by.min(deadline));
        let wait = until.saturating_duration_since(now).as_millis().clamp(1, 1000) as libc::c_int;
        // SAFETY: a vector of pollfds of the length given.
        let ready = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, wait) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(RunError::Wait(error));
        }
        if polls.get(3).is_some_and(|poll| poll.revents != 0) {
            return Err(RunError::Wait(io::Error::other("the caller went away")));
        }
        if out_open && polls[0].revents != 0 {
            match read_some(out.as_raw_fd(), &mut chunk).map_err(RunError::Wait)? {
                None => out_open = false,
                Some(read) if stdout.len() + read > stdout_max => return Err(RunError::OutputTooLarge(stdout_max)),
                Some(read) => stdout.extend_from_slice(&chunk[..read]),
            }
        }
        if err_open && polls[1].revents != 0 {
            match read_some(err.as_raw_fd(), &mut chunk).map_err(RunError::Wait)? {
                None => err_open = false,
                Some(read) => keep_tail(&mut stderr, &chunk[..read]),
            }
        }
        if connected && reply.is_none() && polls[2].revents != 0 {
            match read_some(connection.as_raw_fd(), &mut chunk).map_err(RunError::Wait)? {
                None => connected = false,
                Some(read) => {
                    replied.extend_from_slice(&chunk[..read]);
                    reply = parse_frame(&replied).map_err(RunError::Wait)?;
                    if reply.is_some() {
                        drained_by = Some(Instant::now() + PIPE_DRAIN_GRACE);
                    }
                }
            }
        }
    }
    match reply {
        Some(Reply::Exited { status }) => Ok(Output {
            status: std::process::ExitStatus::from_raw(status),
            stdout,
            stderr: tail(stderr),
        }),
        _ => Err(RunError::Wait(io::Error::other("the converter broker ended the run without saying how"))),
    }
}

/// A broker for tests: of this crate's and of the backend's (the index
/// worker's converters run through one).
#[cfg(any(test, feature = "test-support"))]
pub mod test_broker {
    use super::*;

    pub(super) fn own_uid() -> u32 {
        // SAFETY: no arguments.
        unsafe { libc::geteuid() }
    }

    /// A broker on a socket of its own, serving each connection on a thread
    /// as systemd starts a unit for each: its socket, and the directory to
    /// keep while it is used.
    pub fn broker_for(clients: Vec<u32>) -> (PathBuf, crate::scratch::ScratchPath) {
        let directory = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "rag-sc18-broker").unwrap();
        let socket = directory.path().join("broker.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let base = directory.path().to_path_buf();
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let Ok(connection) = connection else { return };
                let (clients, base) = (clients.clone(), base.clone());
                std::thread::spawn(move || serve(connection, &clients, &base));
            }
        });
        (socket, directory)
    }

    pub fn broker() -> (PathBuf, crate::scratch::ScratchPath) {
        broker_for(vec![own_uid()])
    }
}

#[cfg(test)]
mod tests {
    use super::test_broker::{broker, broker_for, own_uid};
    use super::*;

    fn shell(script: &str) -> Job {
        Job {
            request: Request {
                program: "sh".to_string(),
                args: vec!["-c".to_string(), script.to_string()],
                ..Request::default()
            },
            ..Job::default()
        }
    }

    const LIMIT: Duration = Duration::from_secs(30);
    const MAX: usize = crate::process::DEFAULT_STDOUT_MAX;

    #[test]
    fn a_peer_not_named_is_refused() {
        let (socket, _directory) = broker_for(vec![own_uid().wrapping_add(1)]);
        let error = shell("echo ran").run_blocking(&socket, None, LIMIT, MAX, None).unwrap_err();
        assert!(error.to_string().contains("may not use the converter broker"), "{error}");
    }

    /// SD-16: who is on the other end is looked at first, before any of the
    /// request is read: a peer that is not named is answered at once, though
    /// it has sent nothing, and does not hold the run for the time a request
    /// is given.
    #[test]
    fn a_peer_not_named_is_answered_before_it_sends_anything() {
        let (server, client) = UnixStream::pair().unwrap();
        let directory = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "rag-sd16").unwrap();
        let base = directory.path().to_path_buf();
        let stranger = own_uid().wrapping_add(1);
        let served = std::thread::spawn(move || serve(server, &[stranger], &base));
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let started = Instant::now();
        let mut reader = &client;
        let mut head = [0u8; 4];
        reader.read_exact(&mut head).expect("the refusal comes with nothing sent");
        let mut body = vec![0u8; u32::from_le_bytes(head) as usize];
        reader.read_exact(&mut body).unwrap();
        let reply: Reply = serde_json::from_slice(&body).unwrap();
        assert!(matches!(&reply, Reply::Refused { reason } if reason.contains("may not use the converter broker")), "{reply:?}");
        assert!(started.elapsed() < Duration::from_secs(2));
        served.join().unwrap().unwrap();
    }

    /// SD-16: the request has one deadline for all of it. A client that
    /// sends nothing, and one that sends a byte every so often (each read
    /// got 30 seconds before), are cut at it.
    #[test]
    fn a_request_is_cut_at_one_deadline() {
        let directory = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "rag-sd16").unwrap();
        for dribbling in [false, true] {
            let (server, client) = UnixStream::pair().unwrap();
            let base = directory.path().to_path_buf();
            let uid = own_uid();
            let served = std::thread::spawn(move || serve_within(server, &[uid], &base, Duration::from_millis(700)));
            let started = Instant::now();
            let sender = std::thread::spawn(move || {
                let mut writer = &client;
                // A frame that says 1000 bytes follow, then a byte at a time.
                if dribbling && writer.write_all(&1000u32.to_le_bytes()).is_ok() {
                    for _ in 0..40 {
                        std::thread::sleep(Duration::from_millis(150));
                        if writer.write_all(b"x").is_err() {
                            break;
                        }
                    }
                }
                // Still connected when the deadline passes.
                std::thread::sleep(Duration::from_millis(1500));
                drop(client);
            });
            // The frame length arrives as the first bytes of the request; the
            // fds a real one carries do not matter to the deadline.
            let error = served.join().unwrap().unwrap_err();
            let took = started.elapsed();
            assert!(took < Duration::from_millis(2500), "dribbling: {dribbling}, cut after {took:?}");
            assert_eq!(error.kind(), io::ErrorKind::TimedOut, "dribbling: {dribbling}: {error}");
            sender.join().unwrap();
        }
    }

    #[test]
    fn only_the_named_programs_start() {
        let (socket, _directory) = broker();
        for program in ["bash", "/bin/sh", "rm"] {
            let mut job = shell("echo ran");
            job.request.program = program.to_string();
            let error = job.run_blocking(&socket, None, LIMIT, MAX, None).unwrap_err();
            assert!(error.to_string().contains("is not a program the broker starts"), "{program}: {error}");
        }
        let mut job = shell("echo ran");
        job.request.env.push(("LD_PRELOAD".to_string(), "/tmp/x.so".to_string()));
        let error = job.run_blocking(&socket, None, LIMIT, MAX, None).unwrap_err();
        assert!(error.to_string().contains("variable"), "{error}");
        // Numbers outside the range, and a count that does not add up.
        let mut job = shell("true");
        job.request.fds = vec![3];
        job.passed = vec![File::open("/dev/null").unwrap()];
        assert!(job.run_blocking(&socket, None, LIMIT, MAX, None).is_err());
        let mut job = shell("true");
        job.request.fds = vec![FIRST_FD];
        assert!(job.run_blocking(&socket, None, LIMIT, MAX, None).is_err());
    }

    /// (The shell's descriptors are listed by a command of its own, with no pipe
    /// and no redirection: a shell that had not yet closed the ends of a
    /// pipeline it was running, or the file of a redirection, showed them in
    /// the list now and then, and the test failed once in a few hundred runs.)
    ///
    /// stdout, stderr and the status come back; a handed-over file is at its
    /// number and is the only descriptor past stdio; a copy is in the run's
    /// directory, which is HOME and the working directory; stdin is given.
    #[test]
    fn a_run_gets_its_files_and_gives_back_its_output() {
        let (socket, directory) = broker();
        let handed = directory.path().join("handed");
        std::fs::write(&handed, "through the number\n").unwrap();
        let copied = directory.path().join("copied");
        std::fs::write(&copied, "a copy\n").unwrap();
        let mut job = shell(
            "cat /dev/fd/100; cat input.txt; [ \"$HOME\" = \"$(pwd)\" ] && echo home; cat; ls /proc/$$/fd; echo to-stderr >&2; exit 3",
        );
        job.request.fds = vec![FIRST_FD];
        job.request.copies = vec!["input.txt".to_string()];
        job.passed = vec![File::open(&handed).unwrap()];
        job.copies = vec![File::open(&copied).unwrap()];
        let output = job.run_blocking(&socket, Some(b"from stdin\n".to_vec()), LIMIT, MAX, None).unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(3), "{printed}");
        assert_eq!(printed, "through the number\na copy\nhome\nfrom stdin\n0\n1\n100\n2\n");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "to-stderr\n");
    }

    #[test]
    fn stdout_past_its_cap_ends_the_run() {
        let (socket, _directory) = broker();
        let error = shell("while :; do echo 0123456789; done").run_blocking(&socket, None, LIMIT, 4096, None).unwrap_err();
        assert!(matches!(error, RunError::OutputTooLarge(4096)), "{error}");
    }

    /// Wait for `pid` to be gone (reaped), up to a few seconds.
    fn gone(pid: &str) -> bool {
        (0..100).any(|_| {
            let alive = std::path::Path::new(&format!("/proc/{pid}")).exists();
            if alive {
                std::thread::sleep(Duration::from_millis(50));
            }
            !alive
        })
    }

    /// Past its limit, and when the caller's future is dropped, the run is
    /// killed: the broker sees the hang-up.
    #[tokio::test]
    async fn a_run_is_killed_at_its_limit_and_when_its_caller_goes() {
        let (socket, directory) = broker();
        for dropped in [false, true] {
            let pid_file = directory.path().join(format!("pid-{dropped}"));
            let mut job = shell("echo $$ > /dev/fd/100; exec sleep 60");
            job.request.fds = vec![FIRST_FD];
            job.passed = vec![File::create(&pid_file).unwrap()];
            if dropped {
                let run = job.run(socket.clone(), None, Duration::from_secs(60), MAX);
                assert!(tokio::time::timeout(Duration::from_secs(1), run).await.is_err());
            } else {
                let error = job.run(socket.clone(), None, Duration::from_secs(1), MAX).await.unwrap_err();
                assert!(matches!(error, RunError::TimedOut(_)), "{error}");
            }
            let pid = std::fs::read_to_string(&pid_file).unwrap();
            assert!(gone(pid.trim()), "{} still runs (dropped: {dropped})", pid.trim());
        }
    }

    /// ffprobe and ffmpeg through the broker as the index worker and the
    /// Whisper service run them: the input as a descriptor at its number
    /// (`-fd 100`), a frame on stdout, a WAV through an output descriptor.
    /// A program off the list never reaches the socket.
    #[test]
    fn ffmpeg_and_ffprobe_run_through_the_broker() {
        use crate::converter::{create_output, installed, skipped, Converter};
        let refused = Converter::through_broker("convert", Path::new("/nonexistent")).run_blocking(LIMIT).unwrap_err();
        assert!(refused.to_string().contains("does not run through the converter broker"), "{refused}");
        if !installed("ffmpeg") || !installed("ffprobe") {
            skipped("ffmpeg is not installed");
            return;
        }
        let (socket, directory) = broker();
        let video = directory.path().join("clip.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc=size=64x48:rate=5:duration=2"])
            .args(["-f", "lavfi", "-i", "sine=duration=2"])
            .args(["-c:v", "mpeg4", "-c:a", "pcm_s16le", "-f", "matroska"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());

        let mut probe = Converter::through_broker("ffprobe", &socket);
        probe.ffmpeg_input(&video).args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"]);
        let output = probe.run_blocking(LIMIT).unwrap();
        let duration: f64 = String::from_utf8_lossy(&output.stdout).trim().parse().unwrap();
        assert!((duration - 2.0).abs() < 0.2, "{duration}");

        let mut frame = Converter::through_broker("ffmpeg", &socket);
        frame
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", "1.0"])
            .ffmpeg_input(&video)
            .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"]);
        let output = frame.run_blocking(LIMIT).unwrap();
        assert!(output.stdout.starts_with(b"\x89PNG"), "{}", String::from_utf8_lossy(&output.stderr));

        let wav_path = directory.path().join("out.wav");
        let wav = create_output(&wav_path).unwrap();
        let mut resample = Converter::through_broker("ffmpeg", &socket);
        resample
            .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .ffmpeg_input(&video)
            .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
            .ffmpeg_output(&wav, &["-f", "wav"]);
        let output = resample.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let written = std::fs::read(&wav_path).unwrap();
        assert!(written.starts_with(b"RIFF") && written.len() > 16000, "{} bytes", written.len());
    }

    /// The setup's socket is the one named here, a unit per connection, and
    /// each run has a dynamic uid (not the backend's converter user, which
    /// systemd would take over it), a PID namespace of its own and no
    /// network; the index worker and the Whisper service wait for it.
    #[test]
    fn the_setup_makes_the_broker_named_here() {
        let setup = crate::setup_script::setup_sources();
        let constants = crate::setup_constants::get();
        let socket = crate::setup_script::rendered_file("", "/etc/systemd/system/rag-convert.socket");
        assert!(socket.contains(&format!("\nListenStream={}\n", constants.converter_socket)), "{socket}");
        assert!(socket.contains("\nAccept=yes\n"), "{socket}");
        // Not open to every local user: the clients' group, 0660 (SD-16).
        assert!(socket.contains(&format!("\nSocketGroup={}\n", constants.converter_clients_group)), "{socket}");
        assert!(socket.contains("\nSocketMode=0660\n") && !socket.contains("0666"), "{socket}");
        let run = crate::setup_script::rendered_file("", "/etc/systemd/system/rag-convert@.service");
        for line in [
            "\nExecStart=/var/lib/rag-system/backend-target/release/rag_convert_run --clients rag-index,rag-ai\n",
            "\nStandardInput=socket\n",
            "\nStandardOutput=journal\n",
            "\nDynamicUser=yes\n",
            "\nUser=rag-convert-run\n",
            "\nPrivatePIDs=yes\n",
            "\nPrivateNetwork=yes\n",
            "\nProtectSystem=strict\n",
            "\nTemporaryFileSystem=/srv/rag-data:ro\n",
            // SD-61: the system calls of a service, and no new namespace.
            "\nSystemCallFilter=@system-service\n",
            "\nSystemCallErrorNumber=EPERM\n",
            "\nRestrictNamespaces=yes\n",
        ] {
            assert!(run.contains(line), "the run unit lacks {line:?}");
        }
        // The same for the units of the index worker and the AI services,
        // which share one list of sandbox lines.
        let sandbox = setup.split("\nai_unit_sandbox_lines() {").nth(1).expect("ai_unit_sandbox_lines");
        let sandbox = &sandbox[..sandbox.find("\n}\n").unwrap()];
        for word in ["SystemCallFilter=@system-service", "SystemCallErrorNumber=EPERM", "SystemCallArchitectures=native", "RestrictNamespaces=yes"] {
            assert!(sandbox.contains(word), "the AI units lack {word}");
        }
        // The binary is this crate's, in the profile's target (the dev and
        // the production place are BACKEND_TARGET_DIR's two values).
        assert_eq!(setup.matches("convert_run_exec=\"$BACKEND_TARGET_DIR/release/rag_convert_run\"\n").count(), 1, "convert_run_exec");
        assert!(!setup.contains("\nRAG_CONVERT_USER=rag-convert-run\n"), "the run's user is not the converter user");
        assert!(setup.contains("rag_index_wants=\"rag-backend.service rag-llama-embedding.service rag-convert.socket "), "the index worker");
        assert!(setup.contains("Wants=rag-convert.socket network-online.target"), "the Whisper service");
    }

    /// SE-38: the embedding server and the parsers of uploaded files share
    /// the user rag-ai, and ProtectProc=invisible hides nothing between
    /// processes of one uid: a taken-over parser could signal llama-server,
    /// and take 127.0.0.1:6900 before systemd started it again. Every unit
    /// of the user has a PID namespace of its own, so none sees another;
    /// Ollama (a user of its own, installed before the setup checks the
    /// systemd version) is the one that keeps the host's.
    #[test]
    fn the_units_of_rag_ai_do_not_see_each_other_in_proc() {
        let setup = crate::setup_script::setup_sources();
        let sandbox = setup.split("\nai_unit_sandbox_lines() {").nth(1).expect("ai_unit_sandbox_lines");
        let sandbox = &sandbox[..sandbox.find("\n}\n").unwrap()];
        let function = format!("ai_unit_sandbox_lines() {{{sandbox}\n}}\n");
        let render = |arguments: &str| -> String {
            let script = format!("RAG_CONTAINER_DATA_DIR=/data\n{function}ai_unit_sandbox_lines {arguments}");
            let output = std::process::Command::new("bash").arg("-c").arg(script).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            String::from_utf8(output.stdout).unwrap()
        };
        // Private by default; only a caller that names keep-pids shares them.
        let private = render("/var/lib/rag-ai '' ''");
        assert!(private.lines().any(|line| line == "PrivatePIDs=yes"), "{private}");
        let kept = render("/usr/share/ollama /models '' keep-pids");
        assert!(!kept.contains("PrivatePIDs"), "{kept}");
        // Each unit written with ${ai_user_lines} (User=rag-ai) calls it so.
        let services = setup.split("\nwrite_app_units() {").nth(1).expect("write_app_units");
        let services = &services[..services.find("\n}\n").unwrap()];
        let units: Vec<&str> = services.split("<<EOF\n").skip(1).map(|unit| &unit[..unit.find("\nEOF\n").unwrap()]).collect();
        let of_rag_ai: Vec<&&str> = units.iter().filter(|unit| unit.contains("\n${ai_user_lines}\n")).collect();
        // The embedding server, the three AI services (one template) and Whisper.
        assert_eq!(of_rag_ai.len(), 3, "the units of rag-ai: {of_rag_ai:?}");
        assert!(of_rag_ai.iter().any(|unit| unit.contains("llama-native-launcher") || unit.contains("${llama_embedding_exec}")), "the embedding server");
        for unit in of_rag_ai {
            assert!(unit.contains("\n$(ai_unit_sandbox_lines \"$RAG_AI_HOME\" "), "{unit}");
            assert!(!unit.contains("keep-pids"), "a unit of rag-ai shares the host's PID namespace: {unit}");
        }
        // Nothing else keeps the host's, but Ollama's drop-in.
        let keepers: Vec<&str> = setup.lines().filter(|line| line.starts_with("$(ai_unit_sandbox_lines") && line.contains("keep-pids")).collect();
        assert_eq!(keepers.len(), 1, "who passes keep-pids: {keepers:?}");
        let ollama = setup.split("sandbox.conf 0644 <<EOF").nth(1).expect("Ollama's drop-in");
        assert!(ollama[..ollama.find("\nEOF\n").unwrap()].contains("keep-pids"), "Ollama");
        // The setup stops on a systemd without the setting.
        let install = setup.split("\nwrite_systemd_services() {").nth(1).expect("write_systemd_services");
        assert!(install[..install.find("\n}\n").unwrap()].contains("require_private_pids"));
    }

    /// SD-62: a run that is not the first process of its own PID namespace
    /// is refused, and the client is told why; the unit asks for the
    /// namespace and `rag_convert_run` checks it.
    #[test]
    fn a_run_outside_a_pid_namespace_of_its_own_is_refused() {
        assert!(isolation_problem(1).is_none());
        let problem = isolation_problem(4242).unwrap();
        assert!(problem.contains("4242") && problem.contains("PrivatePIDs") && problem.contains("257"), "{problem}");
        // The client is told.
        let (server, client) = UnixStream::pair().unwrap();
        refuse_run(&server, problem.clone()).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut reader = &client;
        let mut head = [0u8; 4];
        reader.read_exact(&mut head).unwrap();
        let mut body = vec![0u8; u32::from_le_bytes(head) as usize];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(serde_json::from_slice::<Reply>(&body).unwrap(), Reply::Refused { reason: problem });
        // The binary asks before it serves, and the setup checks the version.
        let main = std::fs::read_to_string(Path::new(crate::source_scan::BACKEND_DIR).join("core/src/bin/rag_convert_run.rs")).unwrap();
        assert!(main.contains("isolation_problem(") && main.find("isolation_problem(") < main.find("serve("), "the run checks before it serves");
        let setup = crate::setup_script::setup_sources();
        let services = setup.split("\nwrite_systemd_services() {").nth(1).expect("write_systemd_services");
        let services = &services[..services.find("\n}\n").unwrap()];
        assert!(services.contains("require_private_pids"), "the setup does not check systemd's version");
    }

    #[test]
    fn a_broker_that_is_not_there_starts_nothing() {
        let error = shell("true").run_blocking(Path::new("/nonexistent/broker.sock"), None, LIMIT, MAX, None).unwrap_err();
        assert!(matches!(error, RunError::Spawn(_)), "{error}");
        assert!(error.to_string().contains("rag-convert.socket"), "{error}");
    }
}
