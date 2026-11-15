//! The one way this crate starts an external converter on a file it did not
//! write: ffmpeg, ffprobe, ImageMagick, exiftool, heif-thumbnailer,
//! JxrDecApp, rsvg-convert, realesrgan-ncnn-vulkan
//! (security-review-2026-10-06.md SR-44), and the index worker's pdftotext
//! and soffice (security-review-2026-10-07.md SC-18).
//!
//! The router runs as root, and a request is enough to start these on the
//! bytes it sent. A converter that fell to a crafted file had everything
//! root has: the files the callers sent, the router's database (the
//! endpoints' keys), the tokens under /etc/ai-router. So each one starts
//! here, and runs
//!
//! - as the converter user ([`CONVERTER_USER`], made by the setup), with that
//!   user's groups (video / render for the GPU) and `no_new_privs`; the
//!   groups and the container's `/dev` (the GPU's nodes, which the setup
//!   leaves open to every uid) only for a converter that asks for the GPU
//!   ([`Converter::with_gpu`], security-review-2026-10-12.md SE-40): the
//!   others have a `/dev` of their own and none of those groups;
//! - with an emptied environment: a fixed `PATH`, the locale, the GPU
//!   runtimes' variables, and `HOME` / `TMPDIR` in its workspace;
//! - with none of this process's descriptors but the ones handed to it;
//! - in a [`Workspace`] of its own: a directory outside the data directory,
//!   the converter user's and 0700, removed when done.
//!
//! The data directory is root's and 0700 (SR-16), so a converter cannot open
//! a user's file by its path. It gets the file as a descriptor this process
//! opened ([`Converter::input`], [`Converter::stdin_file`]), or as a copy in
//! its workspace for the tools that only take a path ([`Converter::copy_in`]).
//! Opening that descriptor again through `/proc` does not work either: the
//! open is checked against the file's own mode. What a converter makes comes
//! back on its stdout, through a descriptor this process opened
//! ([`Converter::output`]), or as a file in its workspace, read without
//! following links and only if the converter user owns it
//! ([`Workspace::open`]).
//!
//! Not root, the Whisper service as ai-service: they call [`use_broker`] at their start, and their converters go
//! to the converter broker ([`crate::convert_broker`]), where
//! systemd runs each as a uid of its own (security-review-2026-10-07.md
//! SC-18). Without the broker's socket nothing starts. Not root otherwise
//! (tests, a run by hand): there is nobody to become, so the converter runs
//! as this process does, with the rest the same. Root without the converter
//! user (a host the setup has not made it on yet): nothing starts. Falling
//! back to root would undo all of this without a word.

use crate::process::RunError;
use crate::arbiter::media::MediaJobClass;
use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

// The user converters run as when this process is root (a system user
// without a login or a home; the setup puts it in video / render where those
// groups exist), and where their workspaces go: root's and 0711, so a
// converter can reach its own directory by name but cannot list the others,
// nor rename or replace its own. Outside the data directory, and on disk
// rather than the RAM-backed /tmp: an upscale's output or a keyframe pass can
// be large. Both are setup/constants.json's (common::setup_constants).

/// The user the tests become when they run as root (in ai-router-dev): the
/// converter user does not exist there before the setup makes it.
#[cfg(any(test, feature = "test-support"))]
const TEST_USER: &str = "nobody";

/// The `PATH` a converter gets. Not this process's: the converters are
/// system packages, and realesrgan is started by its full path.
pub(crate) const CONVERTER_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// The most a file copied into a workspace ([`Converter::copy_in`]) may
/// hold: a picture for a tool that takes only a path.
pub const COPY_IN_MAX_BYTES: u64 = 1024 * 1024 * 1024;

/// The uids a workspace's converters run as, one per workspace while it
/// lives: `CONVERTER_UID_BASE` and the `CONVERTER_UID_COUNT - 1` above it.
/// Every converter ran as the one converter user, so one that a crafted file
/// took over could read and replace the files of every other converter
/// running then or later, and wait for them with what it left running
/// (security-review-2026-10-07.md SC-12). Root may become a uid no account
/// has; none of these has one, and they sit above the directory's users
/// (`AUTHENTIK_LDAP_UID_START`, and no further than `DIRECTORY_UID_SPAN`
/// above it: `directory_uid_allowed` ends there, which keeps an ACL's `*` off
/// the converters, SD-15) and groups (`AUTHENTIK_LDAP_GID_START`).
pub const CONVERTER_UID_BASE: u32 = 3_000_000;
pub const CONVERTER_UID_COUNT: u32 = 4096;

/// Which converter uids are taken, and where the next search starts: they
/// are handed out in turn, so a uid comes back as late as it can.
struct UidPool {
    next: u32,
    taken: std::collections::HashSet<u32>,
}

fn uid_pool() -> &'static std::sync::Mutex<UidPool> {
    static POOL: OnceLock<std::sync::Mutex<UidPool>> = OnceLock::new();
    POOL.get_or_init(|| std::sync::Mutex::new(UidPool { next: 0, taken: std::collections::HashSet::new() }))
}

/// Whether this process's user namespace maps every uid and gid of the pool
/// (an LXD container maps a range of its own).
fn pool_is_mapped() -> bool {
    static MAPPED: OnceLock<bool> = OnceLock::new();
    *MAPPED.get_or_init(|| {
        let covers = |file: &str| {
            std::fs::read_to_string(file).is_ok_and(|map| {
                map.lines().any(|line| {
                    let fields: Vec<u64> = line.split_whitespace().filter_map(|field| field.parse().ok()).collect();
                    fields.len() == 3
                        && fields[0] <= u64::from(CONVERTER_UID_BASE)
                        && fields[0] + fields[2] >= u64::from(CONVERTER_UID_BASE) + u64::from(CONVERTER_UID_COUNT)
                })
            })
        };
        let mapped = covers("/proc/self/uid_map") && covers("/proc/self/gid_map");
        if !mapped {
            tracing::error!(
                base = CONVERTER_UID_BASE,
                count = CONVERTER_UID_COUNT,
                "the converters' own uids are not mapped in this user namespace; every converter runs as the one converter user"
            );
        }
        mapped
    })
}

/// A converter uid, taken from the pool until this is dropped, and the lock
/// that keeps another process of this host off it meanwhile.
#[derive(Debug)]
struct UidLease(u32, #[allow(dead_code)] Option<File>);

/// Where a process claims a uid of the pool against the others of this host
/// (`<uid>` files, each held with `flock` while the uid is leased). The
/// backend is the one process that leases them; but a test binary, or a second
/// run by hand, has a pool of its own that starts at the same uid, and a
/// workspace that ended killed everything of its uid: the converters of the
/// other process, with SIGKILL (the flake of the probe of the GPU in
/// `common::hwaccel`).
fn uid_claim_dir() -> &'static Path {
    Path::new("/run/ai-router/converter-uids")
}

/// `uid` claimed, or `Ok(None)` where it is held by another process; `Ok(Some(None))`
/// when claims cannot be made here (the directory cannot be made: not root,
/// a read-only `/run`), and the pool of this process alone decides.
fn claim_uid(uid: u32) -> io::Result<Option<Option<File>>> {
    static DIRECTORY: OnceLock<bool> = OnceLock::new();
    let usable = *DIRECTORY.get_or_init(|| {
        let made = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(uid_claim_dir());
        if let Err(error) = &made {
            tracing::warn!(%error, "converter uids are not claimed against other processes of this host");
        }
        made.is_ok()
    });
    if !usable {
        return Ok(Some(None));
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .mode(0o600)
        .open(uid_claim_dir().join(uid.to_string()))?;
    // SAFETY: flock on a descriptor this function owns.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(Some(file)));
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

impl UidLease {
    /// A free uid, or `None` when the pool cannot be used here.
    fn take() -> io::Result<Option<UidLease>> {
        if !pool_is_mapped() {
            return Ok(None);
        }
        let mut pool = uid_pool().lock().map_err(|_| io::Error::other("the converter uid pool is poisoned"))?;
        for step in 0..CONVERTER_UID_COUNT {
            let offset = (pool.next + step) % CONVERTER_UID_COUNT;
            let uid = CONVERTER_UID_BASE + offset;
            if pool.taken.contains(&uid) {
                continue;
            }
            // Held by another process of this host: not this one's to take.
            let claim = match claim_uid(uid) {
                Ok(Some(claim)) => claim,
                Ok(None) => continue,
                // A claim that cannot be made is no reason for a converter
                // not to start: this process's own pool decides.
                Err(error) => {
                    tracing::warn!(%error, uid, "a converter uid could not be claimed against other processes");
                    None
                }
            };
            pool.taken.insert(uid);
            pool.next = (offset + 1) % CONVERTER_UID_COUNT;
            return Ok(Some(UidLease(uid, claim)));
        }
        Err(io::Error::new(io::ErrorKind::WouldBlock, "every converter uid is in use"))
    }
}

impl Drop for UidLease {
    fn drop(&mut self) {
        if let Ok(mut pool) = uid_pool().lock() {
            pool.taken.remove(&self.0);
        }
    }
}

fn is_pool_uid(uid: u32) -> bool {
    (CONVERTER_UID_BASE..CONVERTER_UID_BASE + CONVERTER_UID_COUNT).contains(&uid)
}

/// `base` (the converter user, with its groups) as `uid`: its own group
/// `uid` in place of the converter user's, the rest of the groups (video /
/// render for the GPU) kept for a converter that uses the GPU
/// ([`Converter::with_gpu`]); the others drop them in [`enter`].
fn as_run_uid(base: &Identity, uid: u32) -> Identity {
    match base {
        Identity::Become { gid, groups, .. } => {
            let mut groups: Vec<u32> = groups.iter().copied().filter(|group| group != gid).collect();
            groups.push(uid);
            groups.sort_unstable();
            groups.dedup();
            Identity::Become { uid, gid: uid, groups }
        }
        Identity::Keep => Identity::Keep,
    }
}

/// Kill every process running as `identity`'s uid: `kill -1` as that uid
/// reaches them all, the ones that left their process group with it. The
/// shell's own `kill` (procps' reads `-1` as an option).
fn kill_everything_of(identity: &Identity) {
    if let Identity::Become { .. } = identity {
        let mut command = confined_command(OsStr::new("sh"), identity, Path::new("/"));
        command
            .args(["-c", "kill -9 -1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = crate::process::run_blocking(command, Duration::from_secs(10));
    }
}

/// The rights a converter runs with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    /// This process is root: the converter becomes this user.
    Become { uid: u32, gid: u32, groups: Vec<u32> },
    /// This process is not root: the converter runs as it does.
    Keep,
}

impl Identity {
    /// The uid a converter's files are owned by.
    fn owner(&self) -> u32 {
        match self {
            Identity::Become { uid, .. } => *uid,
            // SAFETY: no arguments.
            Identity::Keep => unsafe { libc::geteuid() },
        }
    }
}

/// Who a converter becomes in a process running as `euid`: `user`, with its
/// groups, when that is root; nobody new otherwise. Root without `user`
/// (or with a `user` that is itself root) is an error, never root again.
pub(crate) fn resolve(euid: u32, user: &str) -> io::Result<Identity> {
    if euid != 0 {
        return Ok(Identity::Keep);
    }
    let account = users::get_user_by_name(user).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("the converter user {user} does not exist (the setup makes it); converters are not run as root"),
        )
    })?;
    let (uid, gid) = (account.uid(), account.primary_group_id());
    if uid == 0 || gid == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the converter user {user} is root's uid or group"),
        ));
    }
    let mut groups: Vec<u32> = users::get_user_groups(user, gid)
        .unwrap_or_default()
        .iter()
        .map(|group| group.gid())
        .filter(|group| *group != 0)
        .collect();
    groups.push(gid);
    groups.sort_unstable();
    groups.dedup();
    Ok(Identity::Become { uid, gid, groups })
}

/// [`resolve`] for this process, cached once it succeeds. A failure is
/// tried again on the next converter: the setup may make the user while
/// the backend runs.
pub(crate) fn identity() -> io::Result<Identity> {
    static RESOLVED: OnceLock<Identity> = OnceLock::new();
    if let Some(found) = RESOLVED.get() {
        return Ok(found.clone());
    }
    #[cfg(any(test, feature = "test-support"))]
    let user = TEST_USER;
    #[cfg(not(any(test, feature = "test-support")))]
    let user = crate::setup_constants::get().converter_user.as_str();
    // SAFETY: no arguments.
    let euid = unsafe { libc::geteuid() };
    match resolve(euid, user) {
        Ok(found) => Ok(RESOLVED.get_or_init(|| found).clone()),
        Err(error) => {
            static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::error!(%error, "converters (ffmpeg, ImageMagick, exiftool, ...) cannot start; thumbnails, previews, conversions and media probes fail until the user exists");
            }
            Err(error)
        }
    }
}

/// Whether converters can start in this process (as root: the converter
/// user exists). A caller that records "nothing came of this file" asks
/// first, so that a host without the user does not mark every file it met.
pub fn can_start() -> bool {
    identity().is_ok()
}

/// Whether a converter keeps the variable `name` of this process: what
/// [`crate::process::child_keeps_variable`] keeps, but the user's
/// own places (`HOME`, `TMPDIR`, the XDG directories, who it is), which are
/// root's here. `PATH`, `HOME` and `TMPDIR` are set anew.
fn converter_keeps_variable(name: &str) -> bool {
    crate::process::child_keeps_variable(name)
        && !matches!(name, "PATH" | "HOME" | "TMPDIR" | "USER" | "LOGNAME")
        && !name.starts_with("XDG_")
}

/// `fd` close-on-exec, and every descriptor above it. Called in the child
/// before exec, so only system calls: no allocation, no locks.
pub(crate) fn close_on_exec_from(first: u32) -> io::Result<()> {
    // SAFETY: close_range takes three integers and touches no memory.
    let done = unsafe { libc::syscall(libc::SYS_close_range, first, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) };
    if done == 0 {
        return Ok(());
    }
    // A kernel before 5.11: each descriptor in turn, up to the limit.
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: a valid out-parameter.
    let top = if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } == 0 {
        limit.rlim_cur.min(1 << 20) as i32
    } else {
        65536
    };
    for fd in first as i32..top {
        // SAFETY: F_SETFD on a number that may not be open; EBADF is fine.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok(())
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// A network namespace with nothing in it (not even a loopback that is up),
/// made once, the first time a converter needs it, and kept for the rest of
/// this process: a converter enters it, rather than a new one each run.
///
/// A converter ran in the backend's network: one that a crafted file took
/// over could reach the services on the loopback that ask for no key
/// (Ollama, Collabora) and send what it read anywhere
/// (security-review-2026-10-07.md SC-13). None keeps the network now: the one
/// that did, yt-dlp, went with the chat (chat-product-split-a3-2026-11-15.md).
///
/// `None` when it cannot be made (not root, or a kernel or container that
/// refuses): the converters then run in this process's network, and the
/// first failure is logged.
fn empty_network() -> Option<RawFd> {
    static NETWORK: OnceLock<Option<File>> = OnceLock::new();
    NETWORK
        .get_or_init(|| {
            // On a thread of its own: unshare moves the calling thread only,
            // and the handle keeps the namespace once the thread is gone.
            let made = std::thread::spawn(|| -> io::Result<File> {
                // SAFETY: unshare takes a flag and touches no memory.
                check(unsafe { libc::unshare(libc::CLONE_NEWNET) })?;
                File::open("/proc/thread-self/ns/net")
            })
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the thread making it panicked")));
            match made {
                Ok(file) => Some(file),
                Err(error) => {
                    tracing::error!(%error, "an empty network namespace for the converters could not be made; they run in the backend's network");
                    None
                }
            }
        })
        .as_ref()
        .map(|file| file.as_raw_fd())
}

/// The processes and threads one converter's uid may have, the size one
/// file it writes may reach, and no core dumps (SC-17). The uid is the
/// workspace's own (SC-12), so the count is per conversion.
const CONVERTER_NPROC: libc::rlim_t = 1024;
const CONVERTER_FSIZE: libc::rlim_t = 128 * 1024 * 1024 * 1024;

fn set_limit(resource: libc::__rlimit_resource_t, value: libc::rlim_t) -> io::Result<()> {
    let limit = libc::rlimit { rlim_cur: value, rlim_max: value };
    // SAFETY: a valid rlimit read by the call.
    check(unsafe { libc::setrlimit(resource, &limit) })
}

/// `<the backend's cgroup>/converters/cgroup.procs`, open for writing, once
/// [`prepare_cgroup`] has set it up: a converter writes itself into it
/// before it starts, and runs under its task and memory caps.
fn converters_cgroup() -> Option<RawFd> {
    CONVERTERS_CGROUP.get().and_then(|file| file.as_ref()).map(|file| file.as_raw_fd())
}

static CONVERTERS_CGROUP: OnceLock<Option<File>> = OnceLock::new();

/// Under a unit that delegates its cgroup (`Delegate=yes`, as the setup
/// writes ai-router's), split it: this process into `main`, and a
/// `converters` cgroup capped at `FS_CONVERTER_TASKS_MAX` tasks and
/// `FS_CONVERTER_MEMORY_MAX` of memory (and no swap), which every converter
/// joins, and the CPU shared in turn with the rest of the unit. A
/// converter that a crafted file took over filled the backend's own cgroup
/// with tasks, and the backend could start no thread (Web, FUSE, WebDAV
/// stopped), or used its memory (security-review-2026-10-07.md SC-17).
/// Elsewhere (a unit without delegation, tests, a run by hand) it does
/// nothing; the rlimits still apply. Called once at the start, before any
/// converter runs.
pub fn prepare_cgroup() {
    let made = CONVERTERS_CGROUP.get_or_init(|| {
        if !matches!(identity(), Ok(Identity::Become { .. })) {
            return None;
        }
        let own = std::fs::read_to_string("/proc/self/cgroup").ok()?;
        let relative = own.lines().find_map(|line| line.strip_prefix("0::"))?.trim().to_string();
        if !relative.ends_with(".service") {
            return None;
        }
        let base = Path::new("/sys/fs/cgroup").join(relative.trim_start_matches('/'));
        if !cgroup_is_delegated(&base) {
            tracing::warn!(
                cgroup = %base.display(),
                "the backend's unit does not delegate its cgroup (Delegate=yes, the setup writes it); converters run without their own task and memory caps"
            );
            return None;
        }
        match split_cgroup(&base) {
            Ok(file) => Some(file),
            Err(error) => {
                tracing::error!(%error, cgroup = %base.display(), "the converters' cgroup could not be set up; they run without their own task and memory caps");
                None
            }
        }
    });
    if made.is_some() {
        tracing::info!("converters run in a cgroup of their own");
    }
}

/// Whether systemd delegated `cgroup` to the unit (it marks it so).
fn cgroup_is_delegated(cgroup: &Path) -> bool {
    let Ok(path) = CString::new(cgroup.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    let mut value = [0u8; 8];
    // SAFETY: valid NUL-terminated strings and a buffer of the length given.
    let read = unsafe {
        libc::getxattr(path.as_ptr(), c"user.delegate".as_ptr(), value.as_mut_ptr().cast(), value.len())
    };
    read > 0 && value[0] == b'1'
}

/// A `pids.max` / `memory.max` value: digits with an optional K, M, G or T,
/// or `max`.
fn cgroup_limit(value: &str) -> Option<String> {
    let value = value.trim();
    let digits = value.strip_suffix(['K', 'M', 'G', 'T']).unwrap_or(value);
    (value == "max" || (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))).then(|| value.to_string())
}

fn split_cgroup(base: &Path) -> io::Result<File> {
    let tasks = crate::env::env_positive_u64("FS_CONVERTER_TASKS_MAX", 2048).to_string();
    let memory_setting = crate::env::env_string("FS_CONVERTER_MEMORY_MAX", "8G");
    let memory = cgroup_limit(&memory_setting).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, format!("FS_CONVERTER_MEMORY_MAX={memory_setting:?} is not a size"))
    })?;
    for name in ["main", "converters"] {
        match std::fs::create_dir(base.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    // The unit's own cgroup may hold no process once its controllers are
    // turned on for the ones below it: this process goes to `main` first.
    std::fs::write(base.join("main/cgroup.procs"), std::process::id().to_string())?;
    std::fs::write(base.join("cgroup.subtree_control"), "+pids +memory")?;
    // The CPU's too, where the unit has it: without it the router's own threads and every
    // thread of every converter compete as equals in the unit's cgroup, and with it `main` and
    // `converters` share the unit's CPU in turn (a weight, not a cap: a converter may use all of
    // it while nothing else wants any).
    let _ = std::fs::write(base.join("cgroup.subtree_control"), "+cpu");
    std::fs::write(base.join("converters/pids.max"), tasks)?;
    std::fs::write(base.join("converters/memory.max"), memory)?;
    // No swap on top of the memory cap: a converter over it is killed, instead of filling the
    // host's swap and slowing every service on it. Only where the kernel counts swap.
    let _ = std::fs::write(base.join("converters/memory.swap.max"), "0");
    std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open(base.join("converters/cgroup.procs"))
}

/// What the child does between fork and exec, after std has set up its
/// stdio and working directory: it joins the converters' cgroup when there
/// is one, none of this process's descriptors survive the exec (the ones
/// handed over are reopened for it after this), it enters `network` when
/// given (an empty network namespace), it takes the converters' rlimits, it
/// gets a mount namespace and an IPC namespace of its own when `mounts` is
/// given (the FUSE mount and the data directory out of sight, its workspace
/// for `/tmp`, SD-15 and SD-21; no IPC shared with the backend, SE-39), the identity is dropped for good, no exec can gain privileges, and
/// the system calls in `seccomp` are refused from here on (SD-61). Unless
/// `gpu` is set (when the child starts: [`Converter::with_gpu`]) it has a
/// `/dev` of its own, and the groups it keeps are its own alone (SE-40).
fn enter(
    become_: Option<&(u32, u32, Vec<u32>)>,
    network: Option<RawFd>,
    cgroup: Option<RawFd>,
    mounts: Option<&crate::converter_sandbox::MountPlan>,
    seccomp: Option<&[libc::sock_filter]>,
    gpu: &std::sync::atomic::AtomicBool,
) -> io::Result<()> {
    if let Some(cgroup) = cgroup {
        // "0": the writer itself. Before anything it could start.
        // SAFETY: write on a descriptor this process holds open, from a
        // static buffer.
        if unsafe { libc::write(cgroup, b"0".as_ptr().cast(), 1) } != 1 {
            return Err(io::Error::last_os_error());
        }
    }
    set_limit(libc::RLIMIT_CORE, 0)?;
    set_limit(libc::RLIMIT_FSIZE, CONVERTER_FSIZE)?;
    if become_.is_some() {
        // Counted per uid: only for a uid of the converter's own.
        set_limit(libc::RLIMIT_NPROC, CONVERTER_NPROC)?;
    }
    if let Some(network) = network {
        // SAFETY: setns on a namespace descriptor this process holds open,
        // while still root.
        check(unsafe { libc::setns(network, libc::CLONE_NEWNET) })?;
    }
    close_on_exec_from(3)?;
    if let Some(mounts) = mounts {
        // While still root: a mount needs the privilege the converter is
        // about to drop.
        mounts.enter(gpu.load(std::sync::atomic::Ordering::Relaxed))?;
    }
    if let Some((uid, gid, groups)) = become_ {
        // The groups that open the GPU (video, render) are only for a
        // converter that uses it.
        let groups: &[u32] = if gpu.load(std::sync::atomic::Ordering::Relaxed) { groups } else { std::slice::from_ref(gid) };
        // SAFETY: plain system calls; `groups` was allocated before the fork.
        unsafe {
            check(libc::setgroups(groups.len(), groups.as_ptr()))?;
            check(libc::setresgid(*gid, *gid, *gid))?;
            check(libc::setresuid(*uid, *uid, *uid))?;
            if libc::setuid(0) == 0 {
                return Err(io::Error::from_raw_os_error(libc::EPERM));
            }
        }
    }
    // SAFETY: as above.
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) })?;
    if let Some(program) = seccomp {
        // After `no_new_privs`, which an unprivileged process needs to install
        // a filter: no new user namespace, no io_uring, bpf, perf and the
        // rest a converter has no use for (SD-61).
        crate::converter_sandbox::seccomp::install(program)?;
    }
    Ok(())
}

/// `program` set up to run as `identity` in `directory`: environment,
/// working directory and the step into the child (see [`enter`]), in the
/// empty network namespace. For the helpers this module
/// runs itself (`rm`, `kill`) in the host's mounts: they run on no file of
/// a user's, and `/` is not a workspace to bind.
fn confined_command(program: &OsStr, identity: &Identity, directory: &Path) -> std::process::Command {
    confined_command_in(program, identity, directory, false, &Arc::default())
}

/// [`confined_command`] for a converter, `contained`: in a mount namespace
/// of its own too, when this process is root. `gpu` is read when it starts:
/// set, it keeps the container's `/dev` and the converter user's groups; not,
/// it has a `/dev` of its own and no group but its own (SE-40).
fn confined_command_in(
    program: &OsStr,
    identity: &Identity,
    directory: &Path,
    contained: bool,
    gpu: &Arc<std::sync::atomic::AtomicBool>,
) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.env_clear();
    for (name, value) in crate::env::environment_matching(converter_keeps_variable) {
        command.env(name, value);
    }
    command
        .env("PATH", CONVERTER_PATH)
        .env("HOME", directory)
        .env("TMPDIR", directory)
        .current_dir(directory)
        .stdin(Stdio::null());
    let become_ = match identity {
        Identity::Become { uid, gid, groups } => Some((*uid, *gid, groups.clone())),
        Identity::Keep => None,
    };
    // Only as root: entering a namespace takes the privilege the converter
    // is about to drop.
    let netns = if become_.is_none() { None } else { empty_network() };
    let cgroup = if become_.is_none() { None } else { converters_cgroup() };
    // Worked out here: the child may make system calls only.
    let mounts = if contained && become_.is_some() {
        crate::converter_sandbox::MountPlan::for_workspace(directory)
    } else {
        None
    };
    // Built before the fork, like the mounts; for a converter, not the
    // helpers (`rm`, `kill`) that this module runs itself.
    let seccomp = contained.then(crate::converter_sandbox::seccomp::filter);
    // SAFETY: `enter` makes system calls only, and allocates nothing.
    let gpu = gpu.clone();
    unsafe {
        command.pre_exec(move || enter(become_.as_ref(), netns, cgroup, mounts.as_ref(), seccomp, &gpu));
    }
    command
}

/// A single path component, for a name in a workspace.
fn component(name: &str) -> io::Result<CString> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name:?} is not a name in the workspace")));
    }
    CString::new(name).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL in a workspace name"))
}

/// `path` opened as a directory, not through a link.
fn open_directory(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
}

/// The directory the workspaces go in, made root's and 0711 if it is not.
fn workspace_base(identity: &Identity) -> io::Result<PathBuf> {
    let base = match identity {
        Identity::Keep => return Ok(std::env::temp_dir()),
        // The tests (as root in ai-router-dev) leave the host's own alone.
        Identity::Become { .. } if cfg!(test) => std::env::temp_dir().join("ai-convert-tests"),
        Identity::Become { .. } => PathBuf::from(&crate::setup_constants::get().converter_workspaces),
    };
    match std::fs::DirBuilder::new().mode(0o711).create(&base) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let directory = open_directory(&base)?;
    let meta = directory.metadata()?;
    if meta.uid() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} belongs to uid {}, not root", base.display(), meta.uid()),
        ));
    }
    if meta.mode() & 0o7777 != 0o711 {
        directory.set_permissions(std::fs::Permissions::from_mode(0o711))?;
    }
    Ok(base)
}

/// A converter's own directory: outside the data directory, the converter
/// user's and 0700, its `HOME`, `TMPDIR` and working directory. Removed when
/// the last handle goes. Files are read out of it by name, through the
/// directory opened when it was made.
#[derive(Debug)]
pub struct Workspace {
    path: PathBuf,
    directory: File,
    identity: Identity,
    /// The uid its converters run as, given back when it is gone.
    lease: Option<UidLease>,
}

impl Workspace {
    /// A new, empty workspace for this process's converters.
    pub fn new() -> io::Result<Arc<Workspace>> {
        Self::create(identity()?)
    }

    fn create(identity: Identity) -> io::Result<Arc<Workspace>> {
        // Its converters run as a uid of their own (SC-12).
        let lease = match identity {
            Identity::Become { .. } => UidLease::take()?,
            Identity::Keep => None,
        };
        let identity = match &lease {
            Some(lease) => as_run_uid(&identity, lease.0),
            None => identity,
        };
        let base = workspace_base(&identity)?;
        let path = base.join(format!("ai-convert-{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        let directory = open_directory(&path)?;
        if let Identity::Become { uid, gid, .. } = &identity {
            if let Err(error) = std::os::unix::fs::fchown(&directory, Some(*uid), Some(*gid)) {
                let _ = std::fs::remove_dir(&path);
                return Err(error);
            }
        }
        Ok(Arc::new(Workspace { path, directory, identity, lease }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `name` in the workspace, opened at the moment of reading: a regular
    /// file that the converter user owns. Not a link (`O_NOFOLLOW`), not a
    /// FIFO left to hang the open (`O_NONBLOCK`), not a file of someone
    /// else's linked in.
    pub fn open(&self, name: &str) -> io::Result<File> {
        let name = component(name)?;
        // SAFETY: a valid directory descriptor and NUL-terminated name.
        let fd = unsafe {
            libc::openat(
                self.directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a descriptor just opened, owned by nobody else.
        let file = unsafe { File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a regular file"));
        }
        if meta.uid() != self.identity.owner() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "not the converter's own file"));
        }
        Ok(file)
    }

    /// The bytes of `name` (see [`Workspace::open`]), if they are at most
    /// `cap`.
    pub fn read(&self, name: &str, cap: u64) -> io::Result<Vec<u8>> {
        let file = self.open(name)?;
        let size = file.metadata()?.len();
        if size > cap {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{size} bytes, past the {cap} allowed")));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > cap {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("grew past the {cap} bytes allowed")));
        }
        Ok(bytes)
    }

    /// Copy `name` (see [`Workspace::open`]) into `to`, a file this process
    /// opened, if it is at most `cap` bytes. Returns the bytes copied.
    pub fn copy_out(&self, name: &str, to: &mut File, cap: u64) -> io::Result<u64> {
        let file = self.open(name)?;
        let size = file.metadata()?.len();
        if size > cap {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{size} bytes, past the {cap} allowed")));
        }
        let copied = io::copy(&mut file.take(cap.saturating_add(1)), to)?;
        if copied > cap {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("grew past the {cap} bytes allowed")));
        }
        Ok(copied)
    }

    /// The names in the workspace now (whatever they are).
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&self.path)? {
            if let Ok(name) = entry?.file_name().into_string() {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    /// A new file `name` in the workspace, for this process to write and the
    /// converter to read: created here (never over something already there,
    /// never through a link) and given to the converter user.
    pub fn create_file(&self, name: &str) -> io::Result<File> {
        let name = component(name)?;
        // SAFETY: a valid directory descriptor and NUL-terminated name.
        let fd = unsafe {
            libc::openat(
                self.directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a descriptor just opened, owned by nobody else.
        let file = unsafe { File::from_raw_fd(fd) };
        if let Identity::Become { uid, gid, .. } = &self.identity {
            std::os::unix::fs::fchown(&file, Some(*uid), Some(*gid))?;
        }
        Ok(file)
    }

    /// A copy of `path` (opened here) as `name` in the workspace, for a tool
    /// that only takes a path; at most [`COPY_IN_MAX_BYTES`].
    pub fn copy_in(&self, path: &Path, name: &str) -> io::Result<()> {
        copy_into(self, path, name).map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
    }

    /// `name` removed from the workspace (a file or a link, not what a link
    /// leads to), by name relative to the directory this holds open.
    pub fn remove_file(&self, name: &str) -> io::Result<()> {
        let name = component(name)?;
        // SAFETY: a valid directory descriptor and NUL-terminated name.
        check(unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) })
    }

    /// Remove what is inside and the directory itself. Files right in it
    /// (what the converters make) go by name relative to the directory this
    /// holds open, which a link cannot lead elsewhere. Anything deeper is
    /// left to `rm` running as the converter: a walk by root of a tree the
    /// converter built could be sent outside it by a directory swapped for a
    /// link in the middle, and a deep enough tree overflows the stack of
    /// std's `remove_dir_all`. As the converter, `rm` can only remove what
    /// the converter could have.
    fn remove(&self) {
        let mut deeper = false;
        if let Ok(names) = self.names() {
            for name in names {
                let Ok(name) = component(&name) else { continue };
                // SAFETY: a valid directory descriptor and NUL-terminated name.
                if unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
                    deeper = true;
                }
            }
        }
        if !deeper && remove_empty(&self.path) {
            return;
        }
        let as_converter = |args: &[&OsStr]| {
            let mut command = confined_command(OsStr::new(args[0]), &self.identity, Path::new("/"));
            command
                .args(&args[1..])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let _ = crate::process::run_blocking(command, Duration::from_secs(300));
        };
        let path = self.path.as_os_str();
        let rm: [&OsStr; 5] = [OsStr::new("rm"), OsStr::new("-rf"), OsStr::new("--one-file-system"), OsStr::new("--"), path];
        as_converter(&rm);
        if remove_empty(&self.path) {
            return;
        }
        // A directory the converter closed to itself (mode 000): open them
        // back up, as the converter, and try once more.
        as_converter(&[OsStr::new("chmod"), OsStr::new("-R"), OsStr::new("u+rwX"), OsStr::new("--"), path]);
        as_converter(&rm);
        if !remove_empty(&self.path) {
            tracing::warn!(path = %self.path.display(), "a converter's workspace could not be removed; the next start sweeps it");
        }
    }
}

/// Remove the empty directory `path`; true when it is gone.
fn remove_empty(path: &Path) -> bool {
    match std::fs::remove_dir(path) {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        // What its converters left running goes first, so nothing writes
        // while the directory is removed, nor waits for the next converter
        // given this uid; the uid goes back to the pool last (`lease`).
        if self.lease.is_some() {
            kill_everything_of(&self.identity);
        }
        self.remove();
    }
}

/// Remove the workspaces a previous run left (it ended before it could).
/// Called once at the backend's start, before any converter runs.
pub fn sweep_workspaces() {
    let Ok(identity) = identity() else { return };
    if identity == Identity::Keep {
        // The temp directory is not ours to sweep; a unit's PrivateTmp goes
        // with the unit.
        return;
    }
    let Ok(base) = workspace_base(&identity) else { return };
    let Ok(entries) = std::fs::read_dir(&base) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_workspace = entry.file_name().to_string_lossy().starts_with("ai-convert-");
        if !is_workspace {
            continue;
        }
        if let Ok(directory) = open_directory(&path) {
            // As the uid it was made for: the converter user's, or one of
            // the pool's (SC-12), whose leftovers are killed first.
            let owner = directory.metadata().map(|meta| meta.uid()).unwrap_or(0);
            let identity = if is_pool_uid(owner) { as_run_uid(&identity, owner) } else { identity.clone() };
            if is_pool_uid(owner) {
                kill_everything_of(&identity);
            }
            drop(Workspace { path, directory, identity, lease: None });
        }
    }
}

/// Where this process's converters go when it is not root, once
/// [`use_broker`] has set it.
static BROKER: OnceLock<PathBuf> = OnceLock::new();

/// Send this process's converters to the converter broker when it is not
/// root: the index worker and the Whisper service call it at their start
/// (SC-18). As root it changes nothing; the converters become a uid of the
/// pool here.
pub fn use_broker() {
    let _ = BROKER.set(PathBuf::from(&crate::setup_constants::get().converter_socket));
}

fn broker() -> Option<&'static Path> {
    // SAFETY: no arguments.
    BROKER.get().filter(|_| unsafe { libc::geteuid() } != 0).map(PathBuf::as_path)
}

/// A converter sent to the broker: the socket, and what goes over it.
#[derive(Debug)]
struct Brokered {
    socket: PathBuf,
    job: crate::convert_broker::Job,
}

/// An external converter, set up to start as the module documentation says.
/// Build it like a `Command`; hand it files with [`Converter::input`],
/// [`Converter::stdin_file`], [`Converter::output`] and
/// [`Converter::copy_in`]; run it with one of the `run` methods, or take the
/// `Command` with [`Converter::into_command`] and keep the workspace until it
/// is done. A step that failed (no converter user, a file that would not
/// open) is reported when it is run, as a [`RunError::Spawn`]; nothing is
/// started then.
pub struct Converter {
    command: std::process::Command,
    workspace: Option<Arc<Workspace>>,
    failed: Option<io::Error>,
    /// The most it may write to stdout (SC-14).
    stdout_max: usize,
    /// Whether it uses the GPU ([`Converter::with_gpu`]); read by the child.
    gpu: Arc<std::sync::atomic::AtomicBool>,
    /// Set when it runs through the broker: the rest but `failed` and
    /// `stdout_max` is not used then.
    brokered: Option<Box<Brokered>>,
}

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Converter")
            .field("program", &self.command.get_program())
            .field("workspace", &self.workspace.as_ref().map(|workspace| workspace.path()))
            .field("failed", &self.failed)
            .field("brokered", &self.brokered.is_some())
            .finish()
    }
}

impl Converter {
    /// `program`, in a new workspace of its own, or through the broker
    /// ([`use_broker`]).
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        if let Some(socket) = broker() {
            return Self::through_broker(program, socket);
        }
        match identity().and_then(Workspace::create) {
            Ok(workspace) => Self::in_workspace(program, &workspace),
            Err(error) => Self::failed(program, error),
        }
    }

    /// `program`, in `workspace` (shared with the converters before and
    /// after it, for files that pass from one to the next).
    pub fn in_workspace(program: impl AsRef<OsStr>, workspace: &Arc<Workspace>) -> Self {
        if broker().is_some() {
            return Self::failed(program, io::Error::other("a shared workspace does not cross the converter broker"));
        }
        let gpu = Arc::default();
        Self {
            command: confined_command_in(program.as_ref(), &workspace.identity, workspace.path(), true, &gpu),
            workspace: Some(workspace.clone()),
            failed: None,
            stdout_max: crate::process::DEFAULT_STDOUT_MAX,
            gpu,
            brokered: None,
        }
    }

    /// `program` through the broker at `socket`: one of
    /// [`crate::convert_broker::PROGRAMS`], by name. It gets the
    /// variables a converter here would (but the loader's), and nothing
    /// else of this process's.
    pub fn through_broker(program: impl AsRef<OsStr>, socket: &Path) -> Self {
        use crate::convert_broker::{Job, Request, PROGRAMS};
        let name = program.as_ref().to_str().unwrap_or_default().to_string();
        let env = crate::env::environment_matching(|name| converter_keeps_variable(name) && !name.starts_with("LD_"))
            .into_iter()
            .filter_map(|(name, value)| Some((name, value.into_string().ok()?)))
            .collect();
        let mut converter = Self {
            command: std::process::Command::new(&program),
            workspace: None,
            failed: None,
            stdout_max: crate::process::DEFAULT_STDOUT_MAX,
            gpu: Arc::default(),
            brokered: Some(Box::new(Brokered {
                socket: socket.to_path_buf(),
                job: Job { request: Request { program: name.clone(), env, ..Request::default() }, ..Job::default() },
            })),
        };
        if !PROGRAMS.contains(&name.as_str()) {
            converter.fail(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{name:?} does not run through the converter broker"),
            ));
        }
        converter
    }

    /// A converter that will not start, for `error`.
    fn failed(program: impl AsRef<OsStr>, error: io::Error) -> Self {
        Self {
            command: std::process::Command::new(program),
            workspace: None,
            failed: Some(error),
            stdout_max: crate::process::DEFAULT_STDOUT_MAX,
            gpu: Arc::default(),
            brokered: None,
        }
    }

    /// What goes to the broker, when this converter goes there.
    fn job(&mut self) -> Option<&mut crate::convert_broker::Job> {
        self.brokered.as_mut().map(|brokered| &mut brokered.job)
    }

    /// `value` as text for the broker's JSON; a step that fails otherwise.
    fn text(&mut self, value: &OsStr) -> Option<String> {
        match value.to_str() {
            Some(text) => Some(text.to_string()),
            None => {
                self.fail(io::Error::new(io::ErrorKind::InvalidInput, format!("{value:?} is not UTF-8, which the broker takes")));
                None
            }
        }
    }

    /// A step the broker does not take: the run fails.
    fn not_brokered(&mut self, what: &str) {
        if self.brokered.is_some() {
            self.fail(io::Error::other(format!("{what} does not cross the converter broker")));
        }
    }

    fn fail(&mut self, error: io::Error) {
        if self.failed.is_none() {
            self.failed = Some(error);
        }
    }

    /// The most this converter may write to stdout before it is killed and
    /// the run fails (security-review-2026-10-07.md SC-14), below
    /// [`crate::process::DEFAULT_STDOUT_MAX`].
    pub fn limit_stdout(&mut self, bytes: usize) -> &mut Self {
        self.stdout_max = bytes.min(crate::process::DEFAULT_STDOUT_MAX);
        self
    }

    /// The workspace the converter runs in (none if it will not start).
    #[cfg(test)]
    pub(crate) fn workspace(&self) -> Option<&Arc<Workspace>> {
        self.workspace.as_ref()
    }

    /// This converter uses the GPU: it keeps the container's `/dev` (the
    /// GPU's nodes) and the converter user's groups (video / render), which
    /// every other converter is without (it has a `/dev` of its own, and no
    /// group but its own). The setup leaves the GPU's nodes open to every
    /// uid, and the GPU is the AI services' too, so only what needs it asks:
    /// ffmpeg's hardware conversion and the probe that decides for it, and
    /// the upscaler (security-review-2026-10-12.md SE-40). Not through the
    /// broker, whose units have no devices.
    pub fn with_gpu(&mut self) -> &mut Self {
        if self.brokered.is_some() {
            self.fail(io::Error::other("a converter that uses the GPU does not run through the converter broker"));
        } else {
            self.gpu.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self
    }

    /// Whether [`Converter::with_gpu`] was called.
    #[cfg(any(test, feature = "test-support"))]
    pub fn uses_gpu(&self) -> bool {
        self.gpu.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The most address space the converter may map (`RLIMIT_AS`), for a
    /// tool with no GPU driver to map more (SC-17). Lowered after the
    /// identity is dropped, which needs no privilege.
    pub fn limit_address_space(&mut self, bytes: u64) -> &mut Self {
        if let Some(job) = self.job() {
            job.request.address_space = Some(job.request.address_space.map_or(bytes, |set| set.min(bytes)));
            return self;
        }
        let limit = bytes as libc::rlim_t;
        // SAFETY: setrlimit only.
        unsafe {
            self.command.pre_exec(move || set_limit(libc::RLIMIT_AS, limit));
        }
        self
    }

    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        if self.brokered.is_some() {
            if let Some(arg) = self.text(arg.as_ref()) {
                self.job().expect("brokered").request.args.push(arg);
            }
            return self;
        }
        self.command.arg(arg);
        self
    }

    pub fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        for arg in args {
            self.arg(arg);
        }
        self
    }

    pub fn stdout(&mut self, stdout: Stdio) -> &mut Self {
        self.not_brokered("a stdout of the caller's");
        self.command.stdout(stdout);
        self
    }

    pub fn stderr(&mut self, stderr: Stdio) -> &mut Self {
        self.not_brokered("a stderr of the caller's");
        self.command.stderr(stderr);
        self
    }

    /// Hand `file` over: the converter inherits it under the number
    /// returned, and nothing else of this process's.
    ///
    /// Through the broker the number is the one it gets there, from
    /// [`crate::convert_broker::FIRST_FD`] up.
    pub fn pass(&mut self, file: File) -> RawFd {
        use crate::convert_broker::{FIRST_FD, MAX_FDS};
        if self.brokered.is_some() {
            let count = self.job().expect("brokered").passed.len();
            if count >= MAX_FDS {
                self.fail(io::Error::other(format!("more than {MAX_FDS} descriptors for the converter broker")));
                return -1;
            }
            let fd = FIRST_FD + count as RawFd;
            let job = self.job().expect("brokered");
            job.request.fds.push(fd);
            job.passed.push(file);
            return fd;
        }
        let fd = file.as_raw_fd();
        // SAFETY: fcntl only; the closure owns the file, so the number stays
        // this file's until the command is gone.
        unsafe {
            self.command.pre_exec(move || {
                let held = file.as_raw_fd();
                check(libc::fcntl(held, libc::F_SETFD, 0))
            });
        }
        fd
    }

    /// `path`, opened here for reading, handed over as a descriptor (see
    /// [`Converter::pass`]); its number, or -1 if it would not open (the run
    /// then fails).
    pub fn input(&mut self, path: &Path) -> RawFd {
        match open_input(path) {
            Ok(file) => self.pass(file),
            Err(error) => {
                self.fail(io::Error::new(error.kind(), format!("{}: {error}", path.display())));
                -1
            }
        }
    }

    /// `path`, opened here, as the converter's stdin.
    pub fn stdin_file(&mut self, path: &Path) -> &mut Self {
        match open_input(path) {
            Ok(file) if self.brokered.is_some() => {
                self.job().expect("brokered").stdin = Some(file);
            }
            Ok(file) => {
                self.command.stdin(Stdio::from(file));
            }
            Err(error) => self.fail(io::Error::new(error.kind(), format!("{}: {error}", path.display()))),
        }
        self
    }

    /// `file`, a file this process opened for writing, handed over (as a
    /// second descriptor of the same open file: its offset is shared).
    pub fn output(&mut self, file: &File) -> RawFd {
        match file.try_clone() {
            Ok(file) => self.pass(file),
            Err(error) => {
                self.fail(error);
                -1
            }
        }
    }

    /// A copy of `path` as `name` in the workspace, for a tool that only
    /// takes a path; at most [`COPY_IN_MAX_BYTES`].
    pub fn copy_in(&mut self, path: &Path, name: &str) -> &mut Self {
        if self.brokered.is_some() {
            // The broker copies it, from a descriptor opened here.
            let opened = open_input(path).and_then(|file| {
                let size = file.metadata()?.len();
                if size > COPY_IN_MAX_BYTES {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{size} bytes, too large to copy for a converter")));
                }
                Ok(file)
            });
            match opened {
                Ok(file) => {
                    let job = self.job().expect("brokered");
                    job.request.copies.push(name.to_string());
                    job.copies.push(file);
                }
                Err(error) => self.fail(io::Error::new(error.kind(), format!("{}: {error}", path.display()))),
            }
            return self;
        }
        let copied = match self.workspace.clone() {
            Some(workspace) => workspace.copy_in(path, name),
            None => return self,
        };
        if let Err(error) = copied {
            self.fail(error);
        }
        self
    }

    /// The command to start, and the workspace to keep until it is done.
    /// Not for a converter that goes to the broker.
    pub fn into_command(self) -> io::Result<(std::process::Command, Arc<Workspace>)> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        if self.brokered.is_some() {
            return Err(io::Error::other("this converter runs through the converter broker"));
        }
        match self.workspace {
            Some(workspace) => Ok((self.command, workspace)),
            None => Err(io::Error::other("the converter has no workspace")),
        }
    }

    /// The run for the broker, when this converter goes there (a step that
    /// failed is its error).
    fn take_brokered(&mut self) -> Result<Option<Brokered>, RunError> {
        let Some(brokered) = self.brokered.take() else { return Ok(None) };
        match self.failed.take() {
            Some(error) => Err(RunError::Spawn(error)),
            None => Ok(Some(*brokered)),
        }
    }

    /// [`crate::process::run`].
    pub async fn run(mut self, limit: Duration) -> Result<Output, RunError> {
        let stdout_max = self.stdout_max;
        if let Some(Brokered { socket, job }) = self.take_brokered()? {
            return job.run(socket, None, limit, stdout_max).await;
        }
        let (command, _workspace) = self.into_command().map_err(RunError::Spawn)?;
        crate::process::run_capped(tokio::process::Command::from(command), limit, stdout_max).await
    }

    /// [`crate::process::run_media_command_capped`].
    pub async fn run_media(mut self, limit: Duration, class: MediaJobClass) -> Result<Output, RunError> {
        let stdout_max = self.stdout_max;
        if let Some(Brokered { socket, job }) = self.take_brokered()? {
            let _slot = crate::arbiter::media::acquire(class).await;
            return job.run(socket, None, limit, stdout_max).await;
        }
        let (command, _workspace) = self.into_command().map_err(RunError::Spawn)?;
        crate::process::run_media_command_capped(tokio::process::Command::from(command), limit, class, stdout_max)
            .await
    }

    /// [`crate::process::run_blocking`].
    pub fn run_blocking(mut self, limit: Duration) -> Result<Output, RunError> {
        let stdout_max = self.stdout_max;
        if let Some(Brokered { socket, job }) = self.take_brokered()? {
            return job.run_blocking(&socket, None, limit, stdout_max, None);
        }
        let (command, _workspace) = self.into_command().map_err(RunError::Spawn)?;
        crate::process::run_blocking_capped(command, limit, stdout_max)
    }

    /// [`crate::process::run_blocking_with_input_capped`].
    pub fn run_blocking_with_input(mut self, input: Vec<u8>, limit: Duration) -> Result<Output, RunError> {
        let stdout_max = self.stdout_max;
        if let Some(Brokered { socket, job }) = self.take_brokered()? {
            return job.run_blocking(&socket, Some(input), limit, stdout_max, None);
        }
        let (command, _workspace) = self.into_command().map_err(RunError::Spawn)?;
        crate::process::run_blocking_with_input_capped(command, input, limit, stdout_max)
    }

    /// [`crate::process::run_media_command_blocking_capped`].
    pub fn run_media_blocking(mut self, limit: Duration, class: MediaJobClass) -> Result<Output, RunError> {
        let stdout_max = self.stdout_max;
        if let Some(Brokered { socket, job }) = self.take_brokered()? {
            let _slot = tokio::runtime::Handle::try_current()
                .ok()
                .map(|runtime| runtime.block_on(crate::arbiter::media::acquire(class)));
            return job.run_blocking(&socket, None, limit, stdout_max, None);
        }
        let (command, _workspace) = self.into_command().map_err(RunError::Spawn)?;
        crate::process::run_media_command_blocking_capped(command, limit, class, stdout_max)
    }
}

/// `path` opened for reading as the regular file it must be, by this
/// process: a pool blob, or `/proc/<pid>/fd/N` for a file a backend opened
/// (`storage::local_read`), which opens that very file again.
fn open_input(path: &Path) -> io::Result<File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    // Back to blocking: the converter inherits the flags of the open file.
    // SAFETY: fcntl on a descriptor this function owns.
    unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        if flags != -1 {
            libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
        }
    }
    Ok(file)
}

fn copy_into(workspace: &Workspace, path: &Path, name: &str) -> io::Result<()> {
    let source = open_input(path)?;
    let size = source.metadata()?.len();
    if size > COPY_IN_MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{size} bytes, too large to copy for a converter")));
    }
    let mut copy = workspace.create_file(name)?;
    let copied = io::copy(&mut source.take(COPY_IN_MAX_BYTES + 1), &mut copy)?;
    if copied > COPY_IN_MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "grew too large to copy for a converter"));
    }
    copy.flush()
}

/// A file this process makes for a converter to write into
/// ([`Converter::output`]): `path`, created anew (an old one replaced, a
/// link not followed), open for reading and writing, since a muxer may seek
/// back over what it wrote.
pub fn create_output(path: &Path) -> io::Result<File> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_dir() => std::fs::remove_file(path)?,
        _ => {}
    }
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(path)
}

/// Empty `file` and go back to its start, for another attempt to write it.
pub fn rewind_output(file: &File) -> io::Result<()> {
    use std::io::Seek;
    file.set_len(0)?;
    let mut handle = file;
    handle.seek(io::SeekFrom::Start(0))?;
    Ok(())
}

/// Say why a test of a converter did not run all the way (no root, a tool
/// that is not installed), so a green run that skipped is not mistaken for
/// one that ran.
#[cfg(any(test, feature = "test-support"))]
pub fn skipped(reason: &str) {
    eprintln!("skipped: {reason}");
}

/// Whether `program` is installed (on the converters' PATH).
#[cfg(any(test, feature = "test-support"))]
pub fn installed(program: &str) -> bool {
    CONVERTER_PATH.split(':').any(|dir| Path::new(dir).join(program).is_file())
}

#[cfg(test)]
mod tests {
    /// A uid claimed by one process is not taken by another until it is let
    /// go: its workspace's end killed everything of the uid, the other
    /// process's converters among it (the flake of the GPU probe).
    #[test]
    fn a_converter_uid_is_claimed_against_other_processes() {
        // Far from the pool's ends, where the pool's own tests and runs work.
        let uid = super::CONVERTER_UID_BASE + super::CONVERTER_UID_COUNT - 1;
        let Ok(Some(Some(first))) = super::claim_uid(uid) else {
            super::skipped("no directory for the claims here (not root)");
            return;
        };
        assert!(matches!(super::claim_uid(uid), Ok(None)), "a second claim of the same uid");
        drop(first);
        assert!(matches!(super::claim_uid(uid), Ok(Some(Some(_)))), "the uid is free again once let go");
    }

    use super::*;

    /// Whether this process is root, so that the converter really becomes
    /// another user. The tests that need it say so and pass without.
    fn root() -> bool {
        // SAFETY: no arguments.
        let root = unsafe { libc::geteuid() } == 0;
        if !root {
            skipped("not root, so the converter runs as this process does");
        }
        root
    }

    fn text(output: &Output) -> String {
        format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
    }

    /// A directory like the data directory after the setup (SR-16): root's
    /// and 0700, with a file in it that only root may read.
    fn closed_directory() -> (crate::scratch::ScratchPath, PathBuf) {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-sr44-data").unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = dir.path().join("blob");
        std::fs::write(&file, b"another user's words").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        (dir, file)
    }

    const LIMIT: Duration = Duration::from_secs(30);

    /// AI-Router's pool of uids is not the chat's (its foundations' 3,100,000
    /// and the 4,095 above it, chat-product-split-b1-2026-11-08.md): a
    /// workspace kills everything of its uid when it ends, and each product
    /// claims its uids in a place of its own, so one pool on one machine would
    /// let either kill the other's converters. The chat's numbers are written
    /// here (its repository, sskrc/ai-chat, writes them too: nothing here can
    /// read it).
    #[test]
    fn the_pool_is_not_the_chats() {
        const CHATS: std::ops::Range<u32> = 3_100_000..3_100_000 + 4096;
        let ours = CONVERTER_UID_BASE..CONVERTER_UID_BASE + CONVERTER_UID_COUNT;
        assert!(ours.end <= CHATS.start || CHATS.end <= ours.start, "{ours:?} meets the chat's {CHATS:?}");
        assert!(!is_pool_uid(CHATS.start) && !is_pool_uid(CHATS.end - 1));
        assert!(is_pool_uid(CONVERTER_UID_BASE) && is_pool_uid(CONVERTER_UID_BASE + CONVERTER_UID_COUNT - 1));
        assert!(!is_pool_uid(CONVERTER_UID_BASE + CONVERTER_UID_COUNT));
    }

    /// As root, a converter becomes the converter user (here `nobody`, the
    /// tests' stand-in), with that user's groups only, and can neither get
    /// root back nor gain it through an exec.
    #[test]
    fn a_converter_runs_as_the_converter_user() {
        let identity = identity().unwrap();
        let mut command = Converter::new("sh");
        command.args(["-c", "id -u; id -g; id -G; grep NoNewPrivs /proc/self/status"]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", text(&output));
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        let lines: Vec<&str> = printed.lines().collect();
        assert!(lines[3].ends_with("\t1"), "no_new_privs: {printed}");
        match identity {
            Identity::Become { uid: base_uid, .. } => {
                assert!(root());
                // A uid of the pool, with the converter user's groups but its
                // own in place of the converter user's (SC-12).
                let run: u32 = lines[0].parse().unwrap();
                assert!(is_pool_uid(run) && run != base_uid, "{printed}");
                let Identity::Become { uid, gid, groups } = as_run_uid(&identity, run) else { unreachable!() };
                assert_eq!(lines[0], uid.to_string());
                assert_eq!(lines[1], gid.to_string());
                let mut seen: Vec<u32> = lines[2].split_whitespace().map(|g| g.parse().unwrap()).collect();
                seen.sort_unstable();
                assert_eq!(seen, groups);
                assert!(!seen.contains(&0), "root's group is not kept");
                assert_ne!(uid, 0);
            }
            Identity::Keep => {
                assert!(!root());
                // SAFETY: no arguments.
                assert_eq!(lines[0], unsafe { libc::geteuid() }.to_string());
            }
        }
    }

    /// SC-17: a converter runs with no core dumps, a cap on its processes
    /// and file sizes, and the address space its caller set; a cgroup value
    /// is checked before it is written.
    #[test]
    fn a_converter_runs_under_limits() {
        // bash: dash has no `ulimit -u`.
        let mut command = Converter::new("bash");
        command.args(["-c", "ulimit -c; ulimit -f; ulimit -v; ulimit -u"]).limit_address_space(2 * 1024 * 1024 * 1024);
        let output = command.run_blocking(LIMIT).unwrap();
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        let lines: Vec<&str> = printed.lines().collect();
        assert_eq!(lines[0], "0", "{printed}");
        assert_eq!(lines[1], (CONVERTER_FSIZE / 1024).to_string(), "{printed}");
        assert_eq!(lines[2], (2 * 1024 * 1024).to_string(), "{printed}");
        if root() {
            assert_eq!(lines[3], CONVERTER_NPROC.to_string(), "{printed}");
        }
        assert_eq!(cgroup_limit("8G").as_deref(), Some("8G"));
        assert_eq!(cgroup_limit(" 2048 ").as_deref(), Some("2048"));
        assert_eq!(cgroup_limit("max").as_deref(), Some("max"));
        for bad in ["", "G", "8GB", "1 0", "-1", "8g\n+memory"] {
            assert!(cgroup_limit(bad).is_none(), "{bad:?}");
        }

        // What the split writes, on a plain directory standing in for the
        // unit's cgroup.
        let base = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-sc17-cgroup").unwrap();
        // The kernel makes a cgroup's files with the directory.
        std::fs::create_dir(base.path().join("converters")).unwrap();
        std::fs::write(base.path().join("converters/cgroup.procs"), "").unwrap();
        let joined = split_cgroup(base.path()).unwrap();
        let read = |name: &str| std::fs::read_to_string(base.path().join(name)).unwrap();
        assert_eq!(read("main/cgroup.procs"), std::process::id().to_string());
        // (A file of the kernel takes each write as one more command; a plain file keeps the last: the CPU's.)
        assert_eq!(read("cgroup.subtree_control"), "+cpu");
        assert_eq!((read("converters/pids.max"), read("converters/memory.max")), ("2048".to_string(), "8G".to_string()));
        assert_eq!(read("converters/memory.swap.max"), "0");
        // SAFETY: write on the descriptor just opened.
        assert_eq!(unsafe { libc::write(joined.as_raw_fd(), b"0".as_ptr().cast(), 1) }, 1);
        assert_eq!(read("converters/cgroup.procs"), "0");
    }

    /// SC-13: a converter has no network: not the loopback, not anywhere.
    #[test]
    fn a_converter_has_no_network() {
        if !root() {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let probe = format!("cat /proc/net/dev | tail -n +3 | cut -d: -f1 | tr -d ' '; (exec 3<>/dev/tcp/127.0.0.1/{port}) 2>/dev/null && echo reached || echo unreachable");
        let mut command = Converter::new("bash");
        command.args(["-c", &probe]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "lo\nunreachable\n", "{}", text(&output));
    }

    /// No converter keeps the network: nothing starts one with it, and there is no way to
    /// (SC-13). The one that did was yt-dlp, which went with the chat
    /// (chat-product-split-a3-2026-11-15.md); `router/src/guards.rs` looks at the router's own
    /// code for the same.
    #[test]
    fn no_converter_keeps_the_network() {
        use crate::source_scan::{production_lines, rust_sources};
        let mut found = Vec::new();
        for (rel, path) in rust_sources() {
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in production_lines(&text) {
                if line.contains("with_network") {
                    found.push(format!("{rel}:{}", n + 1));
                }
            }
        }
        assert!(found.is_empty(), "something keeps the network for a converter: {found:?}");
    }

    /// SC-12: converters of two workspaces run as two uids, so neither can
    /// open the other's files; what one leaves running is killed when its
    /// workspace goes, and its uid comes back to the pool.
    #[test]
    fn each_workspace_runs_as_a_uid_of_its_own() {
        if !root() {
            return;
        }
        let first = Workspace::new().unwrap();
        let second = Workspace::new().unwrap();
        let uid_of = |workspace: &Arc<Workspace>| workspace.identity.owner();
        assert_ne!(uid_of(&first), uid_of(&second));
        assert!(is_pool_uid(uid_of(&first)) && is_pool_uid(uid_of(&second)));

        let mut secret = second.create_file("input.png").unwrap();
        secret.write_all(b"another user's picture").unwrap();
        let mut command = Converter::in_workspace("sh", &first);
        command.args(["-c", &format!("cat {}/input.png", second.path().display())]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(!output.status.success() && output.stdout.is_empty(), "{}", text(&output));

        // A process that left its process group (before the group was
        // killed) stays only until the workspace goes.
        let pid_file = first.path().join("pid");
        let mut command = Converter::in_workspace("sh", &first);
        command.args(["-c", &format!("setsid sleep 60 > /dev/null 2>&1 < /dev/null & echo $! > {}; sleep 0.5", pid_file.display())]);
        assert!(command.run_blocking(LIMIT).unwrap().status.success());
        std::thread::sleep(Duration::from_millis(200));
        let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether the process exists.
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "still running while the workspace lives");
        let uid = uid_of(&first);
        drop(first);
        std::thread::sleep(Duration::from_millis(200));
        // SAFETY: as above.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "killed with its workspace");
        assert!(!uid_pool().lock().unwrap().taken.contains(&uid), "back in the pool");
    }

    /// Root without the converter user starts nothing, and certainly not as
    /// root: the command never runs.
    #[test]
    fn without_the_converter_user_nothing_starts() {
        let missing = resolve(0, "ai-convert-no-such-user").unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        assert!(matches!(resolve(0, "root"), Err(error) if error.kind() == io::ErrorKind::PermissionDenied));
        assert_eq!(resolve(1000, "ai-convert-no-such-user").unwrap(), Identity::Keep);

        let marker = std::env::temp_dir().join(format!("ai-router-sr44-marker-{}", uuid::Uuid::new_v4()));
        let mut command = Converter::failed("sh", missing);
        command.args(["-c", &format!("touch {}", marker.display())]);
        assert!(matches!(command.run_blocking(LIMIT), Err(RunError::Spawn(_))));
        assert!(!marker.exists(), "the command ran");
        assert!(Converter::failed("sh", io::Error::other("x")).into_command().is_err());
    }

    /// The environment is emptied: none of this process's variables but the
    /// locale's and the GPU runtimes', a fixed PATH, and HOME / TMPDIR in the
    /// workspace.
    #[test]
    fn a_converter_starts_with_an_emptied_environment() {
        const SECRET: &str = "AI_ROUTER_SR44_PROBE_INTERNAL_TOKEN";
        crate::env::set_for_test(SECRET, Some("full-token-value"));
        let command = Converter::new("env");
        let workspace = command.workspace().unwrap().path().to_path_buf();
        let output = command.run_blocking(LIMIT).unwrap();
        crate::env::set_for_test(SECRET, None);
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        assert!(!printed.contains(SECRET) && !printed.contains("full-token-value"), "{printed}");
        for line in printed.lines() {
            let (name, value) = line.split_once('=').unwrap();
            match name {
                "PATH" => assert_eq!(value, CONVERTER_PATH),
                "HOME" | "TMPDIR" => assert_eq!(Path::new(value), workspace),
                _ => assert!(converter_keeps_variable(name), "{name} reached the converter"),
            }
        }
        assert!(printed.lines().any(|line| line.starts_with("HOME=")), "{printed}");
    }

    /// None of this process's descriptors reach the converter, even one a
    /// library left without close-on-exec; the ones handed over do, under
    /// the numbers given.
    #[test]
    fn only_the_descriptors_handed_over_reach_the_converter() {
        let (_dir, blob) = closed_directory();
        let opened = File::open(&blob).unwrap();
        // Under a high number: a converter's uid has no passwd entry (SC-12),
        // and bash looking itself up opens an NSS socket at the lowest free
        // one, which a leaked 3 would be mistaken for.
        // SAFETY: F_DUPFD on a descriptor this test owns; the copy is ours.
        let leaked = unsafe { File::from_raw_fd(libc::fcntl(opened.as_raw_fd(), libc::F_DUPFD, 70)) };
        // SAFETY: fcntl on a descriptor this test owns.
        unsafe { libc::fcntl(leaked.as_raw_fd(), libc::F_SETFD, 0) };
        // bash: sh (dash) takes single-digit descriptors only.
        let mut command = Converter::new("bash");
        let passed = command.input(&blob);
        command.args([
            "-c",
            &format!(
                "for fd in {} {passed}; do if [ -e /proc/self/fd/$fd ]; then echo open; else echo closed; fi; done; cat <&{passed}",
                leaked.as_raw_fd()
            ),
        ]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "closed\nopen\nanother user's words", "{}", text(&output));
    }

    /// The converter cannot open a file of the data directory by its path,
    /// nor through this process's `/proc/<pid>/fd`; it reads the file only
    /// through the descriptor it was handed.
    #[test]
    fn the_data_directory_is_out_of_the_converters_reach() {
        if !root() {
            return;
        }
        let (dir, blob) = closed_directory();
        let held = File::open(&blob).unwrap();
        let through_proc = format!("/proc/{}/fd/{}", std::process::id(), held.as_raw_fd());
        for (program, path) in [
            ("cat", blob.to_string_lossy().to_string()),
            ("ls", dir.path().to_string_lossy().to_string()),
            ("cat", through_proc),
        ] {
            let mut command = Converter::new(program);
            command.arg(&path);
            let output = command.run_blocking(LIMIT).unwrap();
            assert!(!output.status.success(), "{path}: {}", text(&output));
            assert!(text(&output).contains("Permission denied"), "{path}: {}", text(&output));
        }
        let mut command = Converter::new("cat");
        command.stdin_file(&blob);
        let output = command.run_blocking(LIMIT).unwrap();
        assert_eq!(output.stdout, b"another user's words");
        // The copy is the converter's own.
        let mut command = Converter::new("cat");
        command.copy_in(&blob, "copy").arg("copy");
        assert_eq!(command.run_blocking(LIMIT).unwrap().stdout, b"another user's words");
    }

    /// What the converter leaves in its workspace is read only if it is a
    /// regular file of the converter's own: a link to a file of root's is
    /// not followed, a FIFO does not hang the read, a file that is not the
    /// converter's is refused, and a size past the cap is refused.
    #[test]
    fn the_workspace_is_read_without_following_links() {
        let (_dir, blob) = closed_directory();
        let workspace = Workspace::new().unwrap();
        let mut command = Converter::in_workspace("sh", &workspace);
        command.args([
            "-c",
            &format!(
                "ln -s {} link.png && mkfifo fifo && mkdir dir && printf made > out.png && head -c 100 /dev/zero > big",
                blob.display()
            ),
        ]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", text(&output));
        assert_eq!(workspace.read("out.png", 64).unwrap(), b"made");
        for name in ["link.png", "fifo", "dir", "missing", "../out.png", "dir/x", ""] {
            assert!(workspace.read(name, 64).is_err(), "{name}");
        }
        assert!(workspace.read("big", 64).is_err(), "past the cap");
        let mut sink = tempfile();
        assert!(workspace.copy_out("link.png", &mut sink, 64).is_err());
        assert_eq!(workspace.copy_out("out.png", &mut sink, 64).unwrap(), 4);
        // A file of someone else's linked in (here: made by root) is not the
        // converter's.
        if root() {
            let foreign = workspace.path().join("foreign");
            std::fs::write(&foreign, b"root's").unwrap();
            assert!(workspace.read("foreign", 64).is_err());
        }
    }

    /// A link the converter makes to a file of its own is not followed
    /// either: `O_NOFOLLOW` alone refuses it, since the file it leads to is
    /// the converter's and passes the owner's check (a link to root's file,
    /// above, is refused by that check as well). As root only: without root
    /// the converter is this process, and the link above leads to a file of
    /// its own already.
    #[test]
    fn a_link_to_the_converters_own_file_is_not_followed() {
        if !root() {
            return;
        }
        let workspace = Workspace::new().unwrap();
        let mut command = Converter::in_workspace("sh", &workspace);
        command.args(["-c", "printf made > out.png && ln -s out.png l2"]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", text(&output));
        assert_eq!(workspace.read("out.png", 64).unwrap(), b"made");
        let refused = workspace.read("l2", 64).unwrap_err();
        assert_eq!(refused.raw_os_error(), Some(libc::ELOOP), "{refused}");
        let mut sink = tempfile();
        assert!(workspace.copy_out("l2", &mut sink, 64).is_err());
    }

    fn tempfile() -> File {
        let path = std::env::temp_dir().join(format!("ai-router-sr44-sink-{}", uuid::Uuid::new_v4()));
        let file = create_output(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        file
    }

    /// The workspace goes with its last handle: the converter's files, a
    /// tree it closed to itself, and a deep one.
    #[test]
    fn the_workspace_is_removed_when_done() {
        let workspace = Workspace::new().unwrap();
        let path = workspace.path().to_path_buf();
        let mut command = Converter::in_workspace("sh", &workspace);
        command.args([
            "-c",
            "printf x > a; printf y > b; mkdir -p closed/inner && printf z > closed/inner/c && chmod 000 closed; \
             d=deep; i=0; while [ $i -lt 300 ]; do mkdir $d/n 2>/dev/null || mkdir -p $d/n; d=$d/n; i=$((i+1)); done",
        ]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", text(&output));
        assert!(path.exists());
        drop(workspace);
        assert!(!path.exists(), "{} is left", path.display());

        // A converter on its own: its workspace goes when the run is over.
        let command = Converter::new("true");
        let path = command.workspace().unwrap().path().to_path_buf();
        assert!(command.run_blocking(LIMIT).unwrap().status.success());
        assert!(!path.exists());
        // And one that will not start leaves nothing behind either.
        let mut command = Converter::new("true");
        command.input(Path::new("/nonexistent/ai-router-sr44"));
        let path = command.workspace().unwrap().path().to_path_buf();
        assert!(matches!(command.run_blocking(LIMIT), Err(RunError::Spawn(_))));
        assert!(!path.exists());
    }

    /// As root, the workspace is the converter user's and 0700, in a
    /// directory of root's that the converter cannot list or write.
    #[test]
    fn the_workspace_is_the_converters_alone() {
        let workspace = Workspace::new().unwrap();
        let meta = std::fs::metadata(workspace.path()).unwrap();
        assert_eq!(meta.mode() & 0o7777, 0o700);
        assert_eq!(meta.uid(), workspace.identity.owner());
        if !root() {
            return;
        }
        let base = workspace.path().parent().unwrap();
        let meta = std::fs::metadata(base).unwrap();
        assert_eq!((meta.uid(), meta.mode() & 0o7777), (0, 0o711));
        let mut command = Converter::in_workspace("sh", &workspace);
        command.args(["-c", &format!("ls {0} || mv {1} {0}/elsewhere || touch {0}/planted", base.display(), workspace.path().display())]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(!output.status.success(), "{}", text(&output));
        assert!(workspace.path().exists() && !base.join("elsewhere").exists() && !base.join("planted").exists());
    }

    /// Every program this crate starts is a converter started here, or one
    /// of the known others below, each for its reason. A new external
    /// program anywhere else fails this test, so that a converter cannot be
    /// added that runs as root on a user's file again.
    #[test]
    fn every_program_the_crate_starts_is_accounted_for() {
        use crate::source_scan::{production_lines, rust_sources};
        const ELSEWHERE: &[(&str, &str)] = &[
            ("core/src/converter.rs", "the launcher itself"),
            ("core/src/convert_broker.rs", "the broker's run, as the uid systemd gave it, of what common::converter built on the client's side (SC-18)"),
            ("core/src/bin/llama-native-launcher.rs", "llama-server, in the ai-whisper unit; texts, not files"),
            ("core/src/gpu_memory.rs", "nvidia-smi, which reads the driver for the memory of a device and of a process: fixed arguments, no user file"),
            ("core/src/native_binaries.rs", "probes of the native binaries, ldconfig, vulkaninfo: fixed arguments, no user file"),
            ("src/common/ai_unit_storage.rs", "the setup's own tool that writes the AI units' drop-ins (SD-54): fixed path, the settings' paths in its environment, no user file"),
            ("src/api/smb.rs", "smbpasswd / pdbedit: the Samba accounts, no user file"),
            ("core/src/whisper_service/runtime.rs", "whisper.cpp in the Whisper service's unit, through contained (SR-38); on WAVs ffmpeg made (SC-18)"),
            ("core/src/embedding_service/child.rs", "llama-server in the embedding service's unit, through contained (SR-38); texts, not files"),
        ];
        let mut found = Vec::new();
        for (rel, path) in rust_sources() {
            if ELSEWHERE.iter().any(|(file, _)| *file == rel) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in production_lines(&text) {
                if line.contains("Command::new(") && !line.trim_start().starts_with("//") {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(
            found.is_empty(),
            "start these through common::converter (or say here why not):\n{}",
            found.join("\n")
        );
    }

    /// The temp files root makes for a converter to write into: created
    /// anew, never through a link, and emptied between attempts.
    #[test]
    fn an_output_file_is_made_anew() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-sr44-out").unwrap();
        let target = dir.path().join("out");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::write(&elsewhere, b"keep").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &target).unwrap();
        let mut file = create_output(&target).unwrap();
        file.write_all(b"partial").unwrap();
        rewind_output(&file).unwrap();
        file.write_all(b"ok").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"ok");
        assert_eq!(std::fs::read(&elsewhere).unwrap(), b"keep");
        assert!(!std::fs::symlink_metadata(&target).unwrap().file_type().is_symlink());
    }

    /// SD-15, SD-21: a converter has a mount namespace of its own. What the
    /// admin and the setup keep out of its sight (the FUSE mount's parent, a
    /// database file) is covered; what it writes in `/tmp` (here a place
    /// standing in for it) is its workspace, which goes with it; and the
    /// host's own mounts are untouched.
    #[test]
    fn a_converter_has_mounts_of_its_own() {
        use crate::converter_sandbox::{with_test_view, Hidden};
        if !root() {
            return;
        }
        // Not in /tmp: a path under what a converter needs is never covered.
        let world = crate::scratch::ScratchPath::directory_in(Path::new("/var/lib"), "ai-router-sd15-world").unwrap();
        let open = |path: &Path| std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        open(world.path());
        let mount_parent = world.path().join("mnt");
        let mount_point = mount_parent.join("rag");
        std::fs::create_dir_all(&mount_point).unwrap();
        open(&mount_parent);
        open(&mount_point);
        // What the FUSE mount shows to a uid an ACL's `*` names.
        std::fs::write(mount_point.join("everyone"), b"readable by all").unwrap();
        std::fs::set_permissions(mount_point.join("everyone"), std::fs::Permissions::from_mode(0o644)).unwrap();
        let database = world.path().join("metadata.db");
        std::fs::write(&database, b"rows").unwrap();
        std::fs::set_permissions(&database, std::fs::Permissions::from_mode(0o644)).unwrap();
        let tmp = world.path().join("tmp");
        std::fs::create_dir(&tmp).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o1777)).unwrap();
        std::fs::write(tmp.join("left-by-the-last"), b"left over").unwrap();
        std::fs::set_permissions(tmp.join("left-by-the-last"), std::fs::Permissions::from_mode(0o666)).unwrap();

        // Without a view of its own, a converter sees the host's mounts.
        let mut command = Converter::new("sh");
        command.args(["-c", &format!("cat {}", mount_point.join("everyone").display())]);
        assert_eq!(command.run_blocking(LIMIT).unwrap().stdout, b"readable by all");

        let hidden = Hidden { dirs: vec![mount_parent.clone()], files: vec![database.clone()], ..Hidden::default() };
        with_test_view(hidden, vec![tmp.clone()], || {
            let workspace = Workspace::new().unwrap();
            let mut command = Converter::in_workspace("sh", &workspace);
            command.args([
                "-c",
                &format!(
                    "ls -A {parent}; echo ---; cat {point}/everyone 2>&1; echo ---; cat {db}; echo ---; ls -A {tmp}; echo ---; printf kept > {tmp}/made; ls -A {tmp}; echo ---; grep -c ' {parent} ' /proc/self/mountinfo",
                    parent = mount_parent.display(),
                    point = mount_point.display(),
                    db = database.display(),
                    tmp = tmp.display(),
                ),
            ]);
            let output = command.run_blocking(LIMIT).unwrap();
            let printed = String::from_utf8_lossy(&output.stdout).to_string();
            let parts: Vec<&str> = printed.split("---\n").collect();
            assert_eq!(parts.len(), 6, "{printed}{}", text(&output));
            assert_eq!(parts[0], "", "the mount's parent is empty: {printed}");
            assert!(parts[1].contains("No such file"), "the mount is out of sight: {printed}");
            assert_eq!(parts[2], "", "the database reads empty: {printed}");
            // The place is the workspace: not what the host has there.
            assert!(!parts[3].contains("left-by-the-last"), "{printed}");
            assert!(parts[4].contains("made") && !parts[4].contains("left-by-the-last"), "{printed}");
            assert_eq!(parts[5].trim(), "1", "covered by one mount: {printed}");
            // What it wrote is in its workspace, as its own.
            assert_eq!(workspace.read("made", 64).unwrap(), b"kept");
        });
        // The host's side is as it was.
        assert_eq!(std::fs::read(mount_point.join("everyone")).unwrap(), b"readable by all");
        assert_eq!(std::fs::read(&database).unwrap(), b"rows");
        assert!(tmp.join("left-by-the-last").exists() && !tmp.join("made").exists());
        let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
        assert!(!mountinfo.contains(&mount_parent.display().to_string()), "this process's mounts are untouched");
    }

    /// SD-15: what a converter needs is never covered, nor anything that
    /// holds it, nor `/`; the workspace's own directory either.
    #[test]
    fn what_a_converter_needs_is_not_covered() {
        use crate::converter_sandbox::{hidden_for, Hidden};
        let hidden = hidden_for("/mnt/app", Some(Path::new("/srv/app-data")), &[], &[]);
        assert_eq!(hidden, Hidden { dirs: vec!["/mnt".into(), "/srv/app-data".into()], ..Hidden::default() });
        // A mount point straight under `/` covers itself, not the root, and
        // so does one whose parent holds something the converters need; one
        // that lies in what they need is left alone.
        for (mount, covered) in [("/rag", "/rag"), ("/var/lib/rag", "/var/lib/rag"), ("/opt/mnt", "/opt/mnt")] {
            let hidden = hidden_for(mount, None, &[], &[]);
            assert_eq!(hidden.dirs, vec![PathBuf::from(covered)], "{mount}");
        }
        for mount in ["/usr/local/rag", "/tmp/rag", "/proc/x"] {
            assert!(hidden_for(mount, None, &[], &[]).dirs.is_empty(), "{mount}");
        }
        for data in ["/", "/usr", "/opt", "/var/lib", "relative/path"] {
            assert!(hidden_for("", Some(Path::new(data)), &[], &[]).dirs.is_empty(), "{data}");
        }
    }

    /// A converter does not see `/run`, where the machine's services have
    /// sockets that every uid may connect to (the resolver's, D-Bus, the journal's, snapd's):
    /// a network of nothing would still have let it ask the resolver to look a name up
    /// (chat-product-split-a3-2026-11-15.md; the chat's copy found it in RS5's review).
    #[test]
    fn a_converter_does_not_see_run() {
        use crate::converter_sandbox::{with_test_view, Hidden};
        if !root() {
            return;
        }
        // The world-writable directories of `/run` (`/run/lock`...) are made again in it: they are the
        // converter's workspace (SE-39), and the only entries.
        let mut writable: Vec<String> = std::fs::read_dir("/run")
            .unwrap()
            .flatten()
            .filter(|entry| entry.metadata().is_ok_and(|meta| meta.is_dir() && std::os::unix::fs::MetadataExt::mode(&meta) & 0o002 != 0))
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        writable.sort();
        let listing = with_test_view(Hidden::default(), Vec::new(), || {
            let workspace = Workspace::new().unwrap();
            let mut command = Converter::in_workspace("sh", &workspace);
            command.args(["-c", "ls -A /run; echo ---; ls -A /run/systemd 2>/dev/null | wc -l; touch /run/x 2>&1 | grep -c Read-only"]);
            String::from_utf8_lossy(&command.run_blocking(LIMIT).unwrap().stdout).to_string()
        });
        let (names, rest) = listing.split_once("---\n").expect("two parts");
        let mut seen: Vec<&str> = names.lines().collect();
        seen.sort_unstable();
        assert_eq!(seen, writable.iter().map(String::as_str).collect::<Vec<_>>(), "a converter sees what the machine's services keep in /run: {listing}");
        assert_eq!(rest, "0\n1\n", "or can write in it, or sees /run/systemd: {listing}");
        // This process's own /run is as it was.
        assert!(std::path::Path::new("/run").read_dir().unwrap().next().is_some() || !std::path::Path::new("/run/systemd").exists());
    }

    /// SD-21: through the places a converter really writes in (`/tmp`,
    /// `/var/tmp`, `/dev/shm`), what it leaves lands in its workspace and
    /// goes with it; the host's directories keep nothing of it.
    #[test]
    fn what_a_converter_leaves_in_tmp_goes_with_its_workspace() {
        use crate::converter_sandbox::{scratch_places, with_test_view, Hidden};
        if !root() {
            return;
        }
        let names = ["ai-router-sd21-a", "ai-router-sd21-b", "ai-router-sd21-c"].map(|name| format!("{name}-{}", uuid::Uuid::new_v4().simple()));
        let places = scratch_places();
        assert_eq!(places.len(), 3);
        let path = with_test_view(Hidden::default(), places.clone(), || {
            let workspace = Workspace::new().unwrap();
            let mut command = Converter::in_workspace("sh", &workspace);
            let writes: Vec<String> = places.iter().zip(&names).map(|(place, name)| format!("printf left > {}/{name}", place.display())).collect();
            command.args(["-c", &format!("{}; cat /tmp/{}", writes.join("; "), names[1])]);
            let output = command.run_blocking(LIMIT).unwrap();
            assert!(output.status.success(), "{}", text(&output));
            // All three are the one workspace: the last place reads what the
            // first wrote.
            assert_eq!(output.stdout, b"left");
            for name in &names {
                assert_eq!(workspace.read(name, 16).unwrap(), b"left", "{name}");
            }
            workspace.path().to_path_buf()
        });
        for (place, name) in places.iter().zip(&names) {
            assert!(!place.join(name).exists(), "{} reached the host's {}", name, place.display());
        }
        assert!(!path.exists(), "the workspace goes with the converter");
    }

    /// SE-39: the IPC a converter makes (SysV shared memory, message queues
    /// and semaphores, a POSIX message queue under `/dev/mqueue`) and a file
    /// it leaves in `/run/lock` (world-writable, like `/tmp`) are in a
    /// namespace and a workspace of its own: the host keeps none of them
    /// when it is done, and the converter sees none of the host's.
    #[test]
    fn what_a_converter_leaves_in_ipc_goes_with_it() {
        use crate::converter_sandbox::{scratch_places, with_test_view, Hidden};
        if !root() {
            return;
        }
        if !installed("python3") {
            skipped("no python3");
            return;
        }
        if !Path::new("/dev/mqueue").is_dir() || !Path::new("/run/lock").is_dir() {
            skipped("no /dev/mqueue or /run/lock here");
            return;
        }
        // The `/run/lock` part is about a world-writable one: that is the host's.
        if std::fs::metadata("/run/lock").map(|metadata| std::os::unix::fs::MetadataExt::mode(&metadata) & 0o002 == 0).unwrap_or(true) {
            skipped("/run/lock is not world-writable here");
            return;
        }
        // `make` leaves one of each under `tag` (`make-and-see` then looks, in
        // the same process); `see` says which of them
        // this process can find (the SysV ones by key in /proc/sysvipc, so
        // the answer is about the namespace and not about an id that two
        // namespaces may both have handed out); `remove` is the cleanup.
        let script = r#"
import ctypes, os, sys
libc = ctypes.CDLL(None, use_errno=True)
libc.mq_open.argtypes = [ctypes.c_char_p, ctypes.c_int, ctypes.c_uint, ctypes.c_void_p]
libc.mq_unlink.argtypes = [ctypes.c_char_p]
mode, tag = sys.argv[1], int(sys.argv[2])
name = "ai-router-se39-%d" % tag
IPC_CREAT, IPC_RMID = 0o1000, 0
def keys(table):
    try:
        with open("/proc/sysvipc/" + table) as rows:
            return {int(row.split()[0]) for row in list(rows)[1:] if row.strip()}
    except OSError:
        return set()
if mode in ("make", "make-and-see"):
    assert libc.shmget(tag, 4096, IPC_CREAT | 0o600) != -1, "shmget"
    assert libc.msgget(tag, IPC_CREAT | 0o600) != -1, "msgget"
    assert libc.semget(tag, 1, IPC_CREAT | 0o600) != -1, "semget"
    assert libc.mq_open(("/" + name).encode(), os.O_CREAT | os.O_RDWR, 0o600, None) != -1, "mq_open"
    with open("/run/lock/" + name, "w") as lock:
        lock.write("left")
if mode in ("see", "make-and-see"):
    print("shm", tag in keys("shm"))
    print("msg", tag in keys("msg"))
    print("sem", tag in keys("sem"))
    # By opening it: /dev/mqueue is whatever namespace it was mounted from.
    queue = libc.mq_open(("/" + name).encode(), os.O_RDWR, 0, None)
    print("mqueue", queue != -1)
    print("mqueue-mount", os.path.exists("/dev/mqueue/" + name))
    print("lock", os.path.exists("/run/lock/" + name))
if mode == "remove":
    if tag in keys("shm"):
        libc.shmctl(libc.shmget(tag, 0, 0), IPC_RMID, None)
    if tag in keys("msg"):
        libc.msgctl(libc.msgget(tag, 0), IPC_RMID, None)
    if tag in keys("sem"):
        libc.semctl(libc.semget(tag, 0, 0), 0, IPC_RMID)
    libc.mq_unlink(("/" + name).encode())
    try:
        os.unlink("/run/lock/" + name)
    except OSError:
        pass
"#;
        let python = |mode: &str, tag: u32| -> String {
            let output = std::process::Command::new("python3").args(["-c", script, mode, &tag.to_string()]).output().unwrap();
            assert!(output.status.success(), "{mode}: {}", text(&output));
            String::from_utf8_lossy(&output.stdout).to_string()
        };
        // Cleans up whatever the test made, also when it fails half way.
        struct Remove<'a>(&'a dyn Fn(&str, u32) -> String, [u32; 2]);
        impl Drop for Remove<'_> {
            fn drop(&mut self) {
                for tag in self.1 {
                    (self.0)("remove", tag);
                }
            }
        }
        // Keys only this run uses.
        let seed = uuid::Uuid::new_v4().as_u128() as u32 & 0xfff0;
        let (host_tag, converter_tag) = (0x5e39_0000 | seed, 0x5e39_0001 | seed);
        let _cleanup = Remove(&python, [host_tag, converter_tag]);
        python("make", host_tag);
        let (sees_the_hosts, sees_its_own) = with_test_view(Hidden::default(), scratch_places(), || {
            let workspace = Workspace::new().unwrap();
            let run = |mode: &str, tag: u32| {
                let mut command = Converter::in_workspace("python3", &workspace);
                command.args(["-c", script, mode, &tag.to_string()]);
                let output = command.run_blocking(LIMIT).unwrap();
                assert!(output.status.success(), "{mode}: {}", text(&output));
                String::from_utf8_lossy(&output.stdout).to_string()
            };
            // Each converter has an IPC namespace of its own: what one makes
            // another does not see, so it is seen by the one that made it.
            (run("see", host_tag), run("make-and-see", converter_tag))
        });
        let left_on_the_host = python("see", converter_tag);
        // And /dev/mqueue shows the converter's own queues, not the host's.
        assert!(sees_its_own.contains("mqueue-mount True"), "/dev/mqueue is not the converter's own: {sees_its_own}");
        for what in ["shm", "msg", "sem", "mqueue", "lock"] {
            assert!(sees_its_own.contains(&format!("{what} True")), "the converter lost its own {what}: {sees_its_own}");
            assert!(left_on_the_host.contains(&format!("{what} False")), "{what} outlived the converter on the host: {left_on_the_host}");
            assert!(sees_the_hosts.contains(&format!("{what} False")), "the converter saw the host's {what}: {sees_the_hosts}");
        }
    }

    /// What a converter prints of its `/dev` (the names in it, one per line),
    /// of its groups (`id -G`), and of what it can do with the devices it
    /// is meant to have, run in `workspace` as the test's own view says.
    fn dev_and_groups(workspace: &Arc<Workspace>, gpu: bool) -> (Vec<String>, Vec<u32>) {
        let mut command = Converter::in_workspace("sh", workspace);
        if gpu {
            command.with_gpu();
        }
        command.args([
            "-c",
            "ls -A1 /dev; echo ---; id -G; echo ---; \
             test \"$(head -c 8 /dev/urandom | wc -c)\" = 8 && echo urandom-ok; \
             test \"$(head -c 8 /dev/zero | wc -c)\" = 8 && echo zero-ok; \
             printf x > /dev/null && echo null-ok; \
             test \"$(readlink /dev/stdout)\" = /proc/self/fd/1 && echo links-ok; \
             printf kept > /dev/shm/in-dev-shm && echo shm-ok; \
             ls /dev/fd > /dev/null && echo fd-ok",
        ]);
        let output = command.run_blocking(LIMIT).unwrap();
        assert!(output.status.success(), "{}", text(&output));
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        let parts: Vec<&str> = printed.split("---\n").collect();
        assert_eq!(parts.len(), 3, "{printed}{}", text(&output));
        let names = parts[0].lines().map(str::to_string).collect();
        let mut groups: Vec<u32> = parts[1].split_whitespace().map(|group| group.parse().unwrap()).collect();
        groups.sort_unstable();
        for worked in ["urandom-ok", "zero-ok", "null-ok", "links-ok", "shm-ok", "fd-ok"] {
            assert!(parts[2].lines().any(|line| line == worked), "{worked} in {printed}");
        }
        assert_eq!(workspace.read("in-dev-shm", 16).unwrap(), b"kept", "/dev/shm is the workspace");
        (names, groups)
    }

    /// SE-40: a converter that says nothing of a GPU runs with a `/dev` of
    /// its own, which holds only what every tool needs (null, zero, full,
    /// random, urandom, tty, the links for the descriptors, and `/dev/shm`,
    /// which is its workspace), not the GPU's nodes (`/dev/dri`, `/dev/nvidia*`,
    /// `/dev/kfd`) that the setup makes world-writable, nor the rest of the
    /// container's; and it is in none of the converter user's groups but its
    /// own (video and render are the ones that open the GPU). One that asks
    /// for the GPU ([`Converter::with_gpu`]: ffmpeg's hardware conversion, its
    /// probe, the upscaler) has the container's `/dev` and the groups as
    /// before.
    #[test]
    fn a_converter_without_a_gpu_has_a_dev_of_its_own() {
        use crate::converter_sandbox::{scratch_places, with_test_view, Hidden};
        if !root() {
            return;
        }
        // A group the tests' user is not in, standing for video and render.
        const GPU_GROUP: u32 = 4242;
        let Identity::Become { uid, gid, mut groups } = identity().unwrap() else { unreachable!("root") };
        groups.push(GPU_GROUP);
        groups.sort_unstable();
        let host: Vec<String> = std::fs::read_dir("/dev").unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
        // What a GPU, the FUSE device and the console are, if this container has them.
        let not_for_everyone: Vec<&str> =
            ["dri", "kfd", "nvidia0", "nvidiactl", "nvidia-uvm", "nvidia-modeset", "fuse", "console", "ptmx", "pts", "mapper", "zfs"]
                .into_iter()
                .filter(|name| host.iter().any(|have| have == name))
                .collect();
        assert!(!not_for_everyone.is_empty(), "this container has none of the devices to look for: {host:?}");
        let (plain, with_gpu) = with_test_view(Hidden::default(), scratch_places(), || {
            let workspace = Workspace::create(Identity::Become { uid, gid, groups: groups.clone() }).unwrap();
            let own = workspace.identity.owner();
            let plain = dev_and_groups(&workspace, false);
            assert_eq!(plain.1, vec![own], "the groups of a converter with no GPU");
            let with_gpu = dev_and_groups(&workspace, true);
            let mut expected = groups.iter().copied().filter(|group| *group != gid).collect::<Vec<_>>();
            expected.push(own);
            expected.sort_unstable();
            assert_eq!(with_gpu.1, expected, "a converter with a GPU keeps the converter user's groups");
            (plain.0, with_gpu.0)
        });
        let allowed = ["null", "zero", "full", "random", "urandom", "tty", "fd", "stdin", "stdout", "stderr", "shm", "mqueue"];
        for name in &plain {
            assert!(allowed.contains(&name.as_str()), "{name} is in a converter's /dev: {plain:?}");
        }
        for name in ["null", "zero", "urandom", "shm"] {
            assert!(plain.iter().any(|have| have == name), "{name} is missing from {plain:?}");
        }
        for name in &not_for_everyone {
            assert!(!plain.iter().any(|have| have == name), "{name} is in a converter's /dev: {plain:?}");
            assert!(with_gpu.iter().any(|have| have == name), "{name} is gone from a converter's /dev that asks for the GPU: {with_gpu:?}");
        }
        // The host's own /dev is as it was.
        assert!(not_for_everyone.iter().all(|name| Path::new("/dev").join(name).exists()));
    }

    /// SD-61: a converter cannot make a user namespace (`unshare`, or `clone`
    /// with the flag; `clone3` answers "no such call", so libc takes `clone`),
    /// nor use io_uring, bpf, perf and the rest a converter has no use for;
    /// and what it does need still works: a fork, a thread, a mapping.
    #[test]
    fn a_converter_cannot_make_a_user_namespace() {
        // Python: ctypes for the raw calls, threads and processes for the rest.
        if !installed("python3") {
            skipped("no python3");
            return;
        }
        let script = r#"
import ctypes, os, sys, threading
libc = ctypes.CDLL(None, use_errno=True)
def call(number, *args):
    ctypes.set_errno(0)
    result = libc.syscall(number, *[ctypes.c_long(a) for a in args])
    return -1 if result == -1 else 0, ctypes.get_errno()
numbers = dict(arg.split("=") for arg in sys.argv[1:])
n = lambda name: int(numbers[name])
print("unshare_user", call(n("unshare"), 0x10000000))
print("unshare_plain", call(n("unshare"), 0))
print("clone_user", call(n("clone"), 0x10000000 | 17, 0, 0, 0, 0))
print("clone3", call(n("clone3"), 0, 0))
for name in ("io_uring_setup", "bpf", "perf_event_open", "userfaultfd", "keyctl", "setns", "mount"):
    print(name, call(n(name), 0, 0, 0, 0, 0))
# What it does need.
done = []
t = threading.Thread(target=lambda: done.append("thread")); t.start(); t.join()
pid = os.fork()
if pid == 0:
    os._exit(7)
_, status = os.waitpid(pid, 0)
done.append("fork:%d" % os.waitstatus_to_exitcode(status))
done.append("spawn:%d" % os.system("true"))
print("works", done)
"#;
        let numbers = [
            ("unshare", libc::SYS_unshare),
            ("clone", libc::SYS_clone),
            ("clone3", libc::SYS_clone3),
            ("io_uring_setup", libc::SYS_io_uring_setup),
            ("bpf", libc::SYS_bpf),
            ("perf_event_open", libc::SYS_perf_event_open),
            ("userfaultfd", libc::SYS_userfaultfd),
            ("keyctl", libc::SYS_keyctl),
            ("setns", libc::SYS_setns),
            ("mount", libc::SYS_mount),
        ];
        let mut command = Converter::new("python3");
        command.args(["-c", script]);
        command.args(numbers.iter().map(|(name, number)| format!("{name}={number}")));
        let output = command.run_blocking(LIMIT).unwrap();
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        assert!(output.status.success(), "{}", text(&output));
        let line = |name: &str| printed.lines().find(|line| line.starts_with(&format!("{name} "))).unwrap_or_else(|| panic!("{name}: {printed}")).to_string();
        let eperm = format!("(-1, {})", libc::EPERM);
        assert!(line("unshare_user").ends_with(&eperm), "{}", line("unshare_user"));
        assert!(!line("unshare_plain").ends_with(&eperm), "an unshare without the flag is not refused here: {}", line("unshare_plain"));
        assert!(line("clone_user").ends_with(&eperm), "{}", line("clone_user"));
        assert!(line("clone3").ends_with(&format!("(-1, {})", libc::ENOSYS)), "{}", line("clone3"));
        for name in ["io_uring_setup", "bpf", "perf_event_open", "userfaultfd", "keyctl", "setns", "mount"] {
            assert!(line(name).ends_with(&eperm), "{}", line(name));
        }
        assert!(line("works").contains("'thread'") && line("works").contains("'fork:7'") && line("works").contains("'spawn:0'"), "{}", line("works"));
    }

    /// The same program, built here, for this architecture: it has a size the
    /// kernel takes (at most 4096 instructions) and the jumps are short.
    #[test]
    fn the_filter_is_a_program_the_kernel_takes() {
        let program = crate::converter_sandbox::seccomp::program();
        assert!(program.len() > 10 && program.len() < 200, "{} instructions", program.len());
    }
}
