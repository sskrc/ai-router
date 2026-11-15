//! What a converter that the backend starts sees of the host
//! (security-review-fixes-2026-10-10.md SD-15, SD-21, SD-61;
//! security-review-fixes-2026-10-12.md SE-39).
//!
//! The backend runs as root with no mount namespace of its own: the FUSE
//! mount it makes has to be seen by everyone. Its converters (ffmpeg,
//! ImageMagick, exiftool, ...) are started from it, ran in that same mount
//! namespace, and a converter that a crafted file took over saw all of it:
//!
//! - the FUSE mount, where an ACL's `*` speaks for the app's users and, once
//!   the converter's uid counted as one, for the converter too (SD-15);
//! - the data directory and the storage the admin set, whose modes are
//!   whatever the host's are;
//! - `/tmp`, `/var/tmp` and `/dev/shm`, which anyone may write, whose files
//!   outlive the uid (the next converter given it reads them), and whose
//!   tmpfs pages stay charged to the converters' cgroup (SD-21).
//!
//! So a converter starts in a mount namespace of its own ([`MountPlan`]): the
//! mounts stay private, the places above are covered by an empty read-only
//! tmpfs (a file, by `/dev/null`), and `/tmp`, `/var/tmp` and `/dev/shm` are
//! its workspace, which is removed when it is done. `ai-convert@.service`
//! does the same with `TemporaryFileSystem=` and `PrivateTmp=`; this is the
//! backend's half of it.
//!
//! The same goes for what else anyone may write and that outlives the uid
//! (SE-39): the SysV and POSIX IPC objects (shared memory, queues,
//! semaphores) belong to an IPC namespace, so a converter has one of its own
//! (`CLONE_NEWIPC`, and `/dev/mqueue` mounted again from it), which goes when
//! the converter does; and the other world-writable directories in `/run` and
//! `/dev` (`/run/lock`) are covered by the workspace like `/tmp`. This is
//! `PrivateIPC=` and `PrivateTmp=` of the unit.
//!
//! And `/run` is covered by an empty tmpfs: the sockets of the machine's
//! services there (the resolver's varlink, D-Bus, the journal's, snapd's,
//! polkit's) are open to every uid, so a converter with no network could still
//! ask the resolver to look a name up (a way to send something out), speak to
//! the journal as any unit or ask D-Bus. A converter reads a file and writes
//! one; it has no use for any of it. The directories of `/run` that anyone may
//! write (`/run/lock`) are made again in it, to be the workspace as before. The
//! broker's runs do the same with `TemporaryFileSystem=/run:ro`
//! (`ai-convert@.service`, A3 of chat-product-split-2026-11-07.md).
//!
//! And the devices (SE-40). The setup attaches the GPU to the container with
//! its nodes open to every uid (`/dev/dri`, `/dev/nvidia*`, `/dev/kfd`), and
//! the GPU is the AI services' too, so a converter that does not use it (the
//! probes, ImageMagick, exiftool, yt-dlp, ffmpeg without the hardware
//! conversion) has a `/dev` of its own: a tmpfs with the nodes every tool
//! opens (`null`, `zero`, `full`, `random`, `urandom`, `tty`), the links for
//! the descriptors, and `/dev/shm` as the workspace. This is
//! `PrivateDevices=yes`; only a converter that says it uses the GPU
//! ([`crate::converter::Converter::with_gpu`]) keeps the container's
//! `/dev`.
//!
//! The converters also lose the system calls that make a new user namespace,
//! and the ones the kernel's recent holes came through ([`seccomp`], SD-61).

use crate::config::BackendConfig;
use std::ffi::{CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// What is covered for the converters: directories (by an empty tmpfs) and
/// files (by `/dev/null`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    pub dirs: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    /// Paths a converter is configured to run from (the upscaler and its
    /// models): a directory that holds one is not covered, whatever else asks
    /// for it. The setup keeps them out of the data directory; a host set up
    /// before that, or by hand, would otherwise have its converter start to
    /// fail with the covering.
    pub keep: Vec<PathBuf>,
}

static HIDDEN: RwLock<Hidden> = RwLock::new(Hidden { dirs: Vec::new(), files: Vec::new(), keep: Vec::new() });

/// The places a converter writes in as if they were the host's: its
/// workspace is bound over each.
const SCRATCH_PLACES: [&CStr; 3] = [c"/tmp", c"/var/tmp", c"/dev/shm"];

/// What a converter that does not use the GPU keeps of `/dev` (SE-40): the
/// device nodes (bound from the container's), the links for the descriptors,
/// and the directories its `/dev/shm` (the workspace) and `/dev/mqueue` (its
/// own queues) are mounted on. Nothing else of the container's is in it.
const DEV: &CStr = c"/dev";
const DEV_NODES: [&str; 6] = ["null", "zero", "full", "random", "urandom", "tty"];
const DEV_LINKS: [(&CStr, &str); 4] =
    [(c"/proc/self/fd", "fd"), (c"/proc/self/fd/0", "stdin"), (c"/proc/self/fd/1", "stdout"), (c"/proc/self/fd/2", "stderr")];
const DEV_DIRS: [&str; 2] = ["shm", "mqueue"];
/// Where the private `/dev` is put together, in the workspace, before it is
/// moved over `/dev`; the (empty) directory is removed after.
const DEV_HOLDER: &str = ".ai-router-dev";

/// Where the converters' POSIX message queues are listed: mounted again, in
/// the converter's own mount namespace, from its own IPC namespace.
const MQUEUE: &CStr = c"/dev/mqueue";
const RUN: &CStr = c"/run";

/// Where to look for directories that anyone may write (`/run/lock`, which
/// is 1777 on most hosts): a converter's workspace is bound over them too.
const WORLD_WRITABLE_ROOTS: [&str; 2] = ["/run", "/dev"];

/// What a converter needs, and so what may not be covered, nor any directory
/// that holds one: the programs and their libraries, the workspaces, the
/// devices.
const NEEDED: &[&str] = &[
    "/opt/ai-router",
    "/usr",
    "/etc",
    "/bin",
    "/sbin",
    "/lib",
    "/lib32",
    "/lib64",
    "/libx32",
    "/proc",
    "/sys",
    "/dev",
    "/run",
    "/tmp",
    "/var/tmp",
    "/var/lib/ai-convert",
];

/// Whether `path` may be covered: a plain absolute path that is not `/` and
/// is not, holds or lies in anything a converter needs (`NEEDED`, and
/// `workspace`, where it runs).
fn may_cover(path: &Path, workspace: Option<&Path>) -> bool {
    use std::path::Component;
    if !path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir)) {
        return false;
    }
    if path.components().count() <= 1 {
        return false;
    }
    // Neither one of those, nor above it (it would cover it), nor below it
    // (a part of what the converter runs from).
    let overlaps = |needed: &Path| needed.starts_with(path) || path.starts_with(needed);
    !NEEDED.iter().any(|needed| overlaps(Path::new(needed))) && !workspace.is_some_and(overlaps)
}

/// The directories under `/run` and `/dev` that anyone may write, other than
/// `places` and the mqueue mount, which have their own treatment, and
/// whatever is, holds or lies in `workspace`: found by looking (a few levels
/// deep, links not followed, at most a few thousand entries), since which
/// there are is the host's.
fn world_writable_dirs(workspace: &Path, places: &[PathBuf]) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = WORLD_WRITABLE_ROOTS.iter().map(PathBuf::from).collect();
    world_writable_dirs_in(&roots, workspace, places, WORLD_WRITABLE_ENTRIES)
}

/// How many entries `world_writable_dirs` looks at before it stops.
const WORLD_WRITABLE_ENTRIES: usize = 4096;

/// `world_writable_dirs` over `roots`, looking at `entries` entries at most.
/// The shallow ones come first (breadth first), so that what the limit cuts
/// off is the deepest, and it says so when it does: a 1777 directory it did
/// not reach is one the converter's workspace is not bound over.
fn world_writable_dirs_in(roots: &[PathBuf], workspace: &Path, places: &[PathBuf], entries: usize) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    const DEPTH: usize = 3;
    let mqueue = Path::new(std::ffi::OsStr::from_bytes(MQUEUE.to_bytes()));
    let overlaps = |path: &Path, other: &Path| path.starts_with(other) || other.starts_with(path);
    let mut found: Vec<PathBuf> = Vec::new();
    let mut looked = 0;
    let mut pending: std::collections::VecDeque<(PathBuf, usize)> = roots.iter().map(|root| (root.clone(), 0)).collect();
    'search: while let Some((dir, depth)) = pending.pop_front() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            looked += 1;
            if looked > entries {
                tracing::warn!(
                    entries,
                    "looking for the directories anyone may write under /run and /dev stopped at its limit; one that was not reached is not covered in the converters' view"
                );
                break 'search;
            }
            let path = entry.path();
            let Ok(metadata) = std::fs::symlink_metadata(&path) else { continue };
            if !metadata.is_dir() {
                continue;
            }
            if path == mqueue || places.iter().any(|place| path.starts_with(place)) || overlaps(&path, workspace) {
                continue;
            }
            if metadata.mode() & 0o002 != 0 {
                // Covering it covers what is under it.
                found.push(path);
            } else if depth + 1 < DEPTH {
                pending.push_back((path, depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// The paths to cover, for this configuration: the data directory, the FUSE
/// mount (its parent when that can go, else the mount point itself), what
/// the admin put outside the data directory (the fs backends' directories,
/// the pools, the Google caches) and `databases` (the settings and the
/// metadata, wherever they are).
pub(crate) fn hidden_for(
    mount_point: &str,
    data_dir: Option<&Path>,
    backends: &[BackendConfig],
    databases: &[PathBuf],
) -> Hidden {
    let mut hidden = Hidden::default();
    let mut dir = |path: &str| {
        let path = PathBuf::from(path.trim());
        if may_cover(&path, None) && !hidden.dirs.contains(&path) {
            hidden.dirs.push(path);
        }
    };
    let mount_point = mount_point.trim().trim_end_matches('/');
    if !mount_point.is_empty() {
        let mount_parent = Path::new(mount_point).parent().map(Path::to_path_buf);
        match mount_parent {
            Some(parent) if may_cover(&parent, None) => dir(&parent.to_string_lossy()),
            // Its parent holds something a converter needs (or is `/`): the
            // mount point alone.
            _ => dir(mount_point),
        }
    }
    if let Some(data) = data_dir {
        dir(&data.to_string_lossy());
    }
    for backend in backends {
        for path in [&backend.path, &backend.google_cache_dir].into_iter().flatten() {
            dir(path);
        }
        for pool in backend.storage_pools.iter().flatten() {
            dir(&pool.path);
        }
    }
    for database in databases {
        if !database.is_absolute() {
            continue;
        }
        let name = database.as_os_str().to_string_lossy().to_string();
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = PathBuf::from(format!("{name}{suffix}"));
            if !hidden.files.contains(&path) {
                hidden.files.push(path);
            }
        }
    }
    // The parents first: a path under one that is covered is not reached.
    hidden.dirs.sort_by_key(|path| path.components().count());
    hidden
}

/// Cover the mount and the storage of `backends` from the converters from
/// now on: called when the backend has its configuration, and again whenever
/// the admin saves it. The data directory is the environment's
/// (`AI_ROUTER_DATA_DIR`, [`crate::data_dir`]).
pub fn hide_from_converters(mount_point: &str, backends: &[BackendConfig]) {
    let data_dir = crate::data_dir::configured();
    let databases = [
        crate::data_dir::system_config_db_path(),
        crate::data_dir::metadata_db_path(),
    ];
    install(hidden_for(
        mount_point,
        data_dir.as_deref(),
        backends,
        &databases,
    ));
}

/// Cover `data_dir` and `also` from the converters from now on, for a process
/// that has no mount and no pools and is told where it keeps its data, and what
/// else on the machine is not for a converter to see, by its own configuration
/// (AI-Router's `data_dir` and `hide_paths`), not by the environment. The caller
/// passes the places; they are not read from `AI_ROUTER_DATA_DIR`, so the two cannot
/// differ (ai-router-client-and-capabilities-2026-11-01.md). `also` is for the
/// storage of another program on the machine (the app that lives beside
/// AI-Router: its data, its FUSE mount, its pools), which a converter of this
/// process would otherwise see (ai-router-security-review-2026-11-01.md RS-4).
///
/// The places covered are returned: the ones a converter needs (its programs,
/// its workspaces) or that are not plain absolute paths are not covered, and
/// each of those is said in the log.
pub fn hide_data_dir_from_converters(data_dir: &Path, also: &[PathBuf]) -> Vec<PathBuf> {
    let mut hidden = hidden_for("", Some(data_dir), &[], &[]);
    for place in also {
        if may_cover(place, None) {
            if !hidden.dirs.contains(place) {
                hidden.dirs.push(place.clone());
            }
        } else {
            tracing::warn!(place = %place.display(), "a place the configuration says to hide from the converters is one they need, or not a plain absolute path: it is not covered");
        }
    }
    // The parents first: a path under one that is covered is not reached.
    hidden.dirs.sort_by_key(|path| path.components().count());
    let covered = hidden.dirs.clone();
    install(hidden);
    covered
}

/// What is covered from now on. A converter's own program, which the setup
/// puts outside the data directory, stays visible.
fn install(mut hidden: Hidden) {
    hidden.keep = ["AI_IMAGE_UPSCALE_BINARY", "AI_IMAGE_UPSCALE_MODEL_DIR"]
        .into_iter()
        .filter_map(crate::env::env_path)
        .collect();
    for dir in &hidden.dirs {
        if let Some(needed) = hidden.keep.iter().find(|needed| needed.starts_with(dir)) {
            tracing::warn!(
                covered = %dir.display(),
                needed = %needed.display(),
                "a converter's own program is in a directory that would be hidden from converters; it is left visible (the setup puts these outside the data directory)"
            );
        }
    }
    if let Ok(mut now) = HIDDEN.write() {
        *now = hidden;
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// A test's own view: what is covered, and where the workspace goes. Not
    /// a process-wide setting, since the tests run side by side. Without one,
    /// a test's converters are not given a mount namespace.
    static TEST_VIEW: std::cell::RefCell<Option<(Hidden, Vec<PathBuf>)>> = const { std::cell::RefCell::new(None) };
}

/// Run `body` with converters started on this thread covering `hidden` and
/// binding their workspace over `places`.
#[cfg(any(test, feature = "test-support"))]
pub fn with_test_view<T>(hidden: Hidden, places: Vec<PathBuf>, body: impl FnOnce() -> T) -> T {
    TEST_VIEW.with(|view| *view.borrow_mut() = Some((hidden, places)));
    let result = body();
    TEST_VIEW.with(|view| *view.borrow_mut() = None);
    result
}

/// Whether this process may make a mount namespace and an IPC namespace
/// (root with CAP_SYS_ADMIN): tried once, on a thread of its own, which
/// `unshare` moves alone. When not,
/// the converters run in the backend's mounts, and the first failure is
/// logged: the same as the empty network (SC-13).
fn mount_namespaces_work() -> bool {
    static WORK: OnceLock<bool> = OnceLock::new();
    *WORK.get_or_init(|| {
        let tried = std::thread::spawn(|| {
            // SAFETY: unshare takes a flag and touches no memory.
            if unsafe { libc::unshare(libc::CLONE_NEWNS | libc::CLONE_NEWIPC) } == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        })
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("the thread trying it panicked")));
        if let Err(error) = &tried {
            tracing::error!(%error, "a mount namespace and an IPC namespace for the converters cannot be made; they run in the backend's mounts, where the storage mounts, the data directory, /tmp and the GPU's nodes in /dev show, and share its IPC");
        }
        tried.is_ok()
    })
}

/// What is covered and where the workspace goes, for the converter being
/// made: the backend's (set by [`hide_from_converters`]), or a test's own.
fn current_view() -> Option<(Hidden, Vec<PathBuf>)> {
    #[cfg(any(test, feature = "test-support"))]
    {
        TEST_VIEW.with(|view| view.borrow().clone())
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        Some((HIDDEN.read().ok()?.clone(), scratch_places()))
    }
}

/// [`SCRATCH_PLACES`] as paths.
pub fn scratch_places() -> Vec<PathBuf> {
    SCRATCH_PLACES.iter().map(|place| PathBuf::from(std::ffi::OsStr::from_bytes(place.to_bytes()))).collect()
}

/// A `/dev` of its own for a converter that does not use the GPU, worked out
/// before the fork (SE-40).
struct PrivateDev {
    holder: CString,
    /// Each node's path in the container, and where it goes in the holder.
    nodes: Vec<(CString, CString)>,
    links: Vec<(&'static CStr, CString)>,
    dirs: Vec<CString>,
}

impl PrivateDev {
    fn for_workspace(workspace: &Path) -> Option<PrivateDev> {
        let cstring = |path: &Path| CString::new(path.as_os_str().as_bytes()).ok();
        let holder = workspace.join(DEV_HOLDER);
        let dev = Path::new(std::ffi::OsStr::from_bytes(DEV.to_bytes()));
        Some(PrivateDev {
            holder: cstring(&holder)?,
            nodes: DEV_NODES.iter().map(|name| Some((cstring(&dev.join(name))?, cstring(&holder.join(name))?))).collect::<Option<_>>()?,
            links: DEV_LINKS.iter().map(|(target, name)| Some((*target, cstring(&holder.join(name))?))).collect::<Option<_>>()?,
            dirs: DEV_DIRS.iter().map(|name| cstring(&holder.join(name))).collect::<Option<_>>()?,
        })
    }

    /// Put the tmpfs together in the holder, then move it over `/dev`. The
    /// nodes are bound while the container's `/dev` is still in view. System
    /// calls only.
    ///
    /// # Safety
    /// Only in the child, in its own mount namespace.
    unsafe fn enter(&self) -> io::Result<()> {
        let check = |result: libc::c_int| if result == -1 { Err(io::Error::last_os_error()) } else { Ok(()) };
        // SAFETY (the whole body): the calls read the NUL-terminated strings
        // given, which live as long as the plan.
        unsafe {
            match check(libc::mkdir(self.holder.as_ptr(), 0o700)) {
                Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {}
                other => other?,
            }
            check(libc::mount(
                c"tmpfs".as_ptr(),
                self.holder.as_ptr(),
                c"tmpfs".as_ptr(),
                libc::MS_NOSUID | libc::MS_NOEXEC,
                c"mode=0755,size=64k,nr_inodes=64".as_ptr().cast(),
            ))?;
            for dir in &self.dirs {
                check(libc::mkdir(dir.as_ptr(), 0o755))?;
            }
            for (node, at) in &self.nodes {
                let made = libc::open(at.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600 as libc::c_uint);
                check(made)?;
                libc::close(made);
                if let Err(error) = check(libc::mount(node.as_ptr(), at.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null())) {
                    // A node the container does not have is not one here: no
                    // empty file in its place.
                    libc::unlink(at.as_ptr());
                    if error.raw_os_error() != Some(libc::ENOENT) {
                        return Err(error);
                    }
                }
            }
            for (target, at) in &self.links {
                check(libc::symlink(target.as_ptr(), at.as_ptr()))?;
            }
            check(libc::mount(self.holder.as_ptr(), DEV.as_ptr(), std::ptr::null(), libc::MS_MOVE, std::ptr::null()))?;
            // What is left of the holder is an empty directory in the workspace.
            libc::rmdir(self.holder.as_ptr());
        }
        Ok(())
    }
}

/// The directories to make in a covered `/run` so that each place under `/run` is there to be bound
/// over: the places and their parents, shallowest first, each once.
fn run_dirs_for<'a>(places: impl Iterator<Item = &'a Path>) -> Vec<CString> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for place in places {
        let Ok(below) = place.strip_prefix("/run") else { continue };
        let mut at = PathBuf::from("/run");
        for part in below.components() {
            at.push(part);
            if !dirs.contains(&at) {
                dirs.push(at.clone());
            }
        }
    }
    dirs.iter().filter_map(|dir| CString::new(dir.as_os_str().as_bytes()).ok()).collect()
}

/// What the child does about mounts, worked out before the fork (the child
/// may make system calls only).
pub(crate) struct MountPlan {
    cover_dirs: Vec<CString>,
    cover_files: Vec<CString>,
    workspace: CString,
    /// Where the workspace is bound: the scratch places, then the other
    /// directories anyone may write (SE-39).
    places: Vec<CString>,
    /// The `/dev` of a converter that does not use the GPU (SE-40).
    private_dev: Option<PrivateDev>,
    /// What is made in the covered `/run` for the places that are under it, parent first.
    run_dirs: Vec<CString>,
}

impl MountPlan {
    /// The plan for a converter in `workspace`, or `None` where there is no
    /// mount namespace to make.
    pub(crate) fn for_workspace(workspace: &Path) -> Option<MountPlan> {
        let (hidden, places) = current_view()?;
        if !mount_namespaces_work() {
            return None;
        }
        let cstring = |path: &Path| CString::new(path.as_os_str().as_bytes()).ok();
        let writable = world_writable_dirs(workspace, &places);
        Some(MountPlan {
            cover_dirs: hidden
                .dirs
                .iter()
                .filter(|dir| may_cover(dir, Some(workspace)) && !hidden.keep.iter().any(|needed| needed.starts_with(dir)))
                .filter_map(|dir| cstring(dir))
                .collect(),
            cover_files: hidden.files.iter().filter_map(|file| cstring(file)).collect(),
            workspace: cstring(workspace)?,
            places: places.iter().chain(&writable).filter_map(|place| cstring(place)).collect(),
            private_dev: Some(PrivateDev::for_workspace(workspace)?),
            run_dirs: run_dirs_for(places.iter().chain(&writable).map(PathBuf::as_path)),
        })
    }

    /// In the child, still root, before the identity is dropped: a mount
    /// namespace of its own with nothing shared back, and an IPC namespace of
    /// its own (SE-39), a `/dev` of its own unless it uses the GPU `gpu`
    /// (SE-40), what is hidden covered, the workspace over the scratch places
    /// and the other directories anyone may write, and the message queues
    /// listed from its own IPC namespace. System calls only.
    pub(crate) fn enter(&self, gpu: bool) -> io::Result<()> {
        let check = |result: libc::c_int| if result == -1 { Err(io::Error::last_os_error()) } else { Ok(()) };
        // A path that is not there (or not what it was when the plan was
        // made) is not an error: there is nothing to cover.
        let absent = |error: &io::Error| matches!(error.raw_os_error(), Some(libc::ENOENT) | Some(libc::ENOTDIR));
        // SAFETY: unshare takes a flag; mount reads the NUL-terminated
        // strings given, which live as long as the plan.
        unsafe {
            check(libc::unshare(libc::CLONE_NEWNS | libc::CLONE_NEWIPC))?;
            check(libc::mount(std::ptr::null(), c"/".as_ptr(), std::ptr::null(), libc::MS_REC | libc::MS_PRIVATE, std::ptr::null()))?;
            // Before the places are bound: the workspace's path is still in
            // view, and `/dev/shm` is made here to be bound over.
            if let (false, Some(dev)) = (gpu, &self.private_dev) {
                dev.enter()?;
            }
            for dir in &self.cover_dirs {
                let covered = check(libc::mount(
                    c"tmpfs".as_ptr(),
                    dir.as_ptr(),
                    c"tmpfs".as_ptr(),
                    libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC | libc::MS_RDONLY,
                    c"mode=0555,size=4k,nr_inodes=2".as_ptr().cast(),
                ));
                if let Err(error) = covered {
                    if !absent(&error) {
                        return Err(error);
                    }
                }
            }
            for file in &self.cover_files {
                let covered = check(libc::mount(c"/dev/null".as_ptr(), file.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()));
                if let Err(error) = covered {
                    if !absent(&error) {
                        return Err(error);
                    }
                }
            }
            // `/run` is covered first, by an empty tmpfs that is made read-only after the places
            // are bound over it: the sockets the machine's services listen on there are open to
            // every uid (0666: the resolver's varlink, D-Bus, the journal's, snapd's, polkit's...),
            // and a converter that has no network could still ask the resolver to look a name up
            // (a way to send something out), speak to the journal as any unit, or ask D-Bus. A
            // converter has no use for any of it: it reads a file and writes one. The
            // world-writable directories in `/run` (`/run/lock`) are made again in it, to be bound
            // from the workspace as before.
            let covered_run = check(libc::mount(
                c"tmpfs".as_ptr(),
                RUN.as_ptr(),
                c"tmpfs".as_ptr(),
                libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC,
                c"mode=0555,size=4k,nr_inodes=16".as_ptr().cast(),
            ));
            let run_is_covered = match covered_run {
                Ok(()) => true,
                Err(error) if absent(&error) => false,
                Err(error) => return Err(error),
            };
            if run_is_covered {
                for dir in &self.run_dirs {
                    check(libc::mkdir(dir.as_ptr(), 0o755))?;
                }
            }
            // The first place is bound from the workspace's path, the rest
            // from that place: once it is bound, the workspace's own path
            // may be under it, and no longer lead anywhere.
            let mut source = self.workspace.as_ptr();
            for place in &self.places {
                match check(libc::mount(source, place.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null())) {
                    Ok(()) => source = place.as_ptr(),
                    Err(error) if absent(&error) => {}
                    Err(error) => return Err(error),
                }
            }
            // /dev/mqueue is the mount of the IPC namespace it was made in:
            // the backend's. Mounted again here it lists this converter's.
            // Should that not go, an empty directory is better than the
            // backend's queues.
            let mounted = check(libc::mount(
                c"mqueue".as_ptr(),
                MQUEUE.as_ptr(),
                c"mqueue".as_ptr(),
                libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC,
                std::ptr::null(),
            ));
            if let Err(error) = mounted {
                if !absent(&error) {
                    check(libc::mount(
                        c"tmpfs".as_ptr(),
                        MQUEUE.as_ptr(),
                        c"tmpfs".as_ptr(),
                        libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC | libc::MS_RDONLY,
                        c"mode=0555,size=4k,nr_inodes=2".as_ptr().cast(),
                    ))?;
                }
            }
            if run_is_covered {
                check(libc::mount(std::ptr::null(), RUN.as_ptr(), std::ptr::null(), libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, std::ptr::null()))?;
            }
        }
        Ok(())
    }
}

/// The system calls a converter may not make (security-review-2026-10-10.md
/// SD-61).
///
/// A converter that a crafted file took over has the kernel's whole system-call
/// surface, and the unprivileged ones are the way in to the kernel's own bugs:
/// a user namespace gives it root over a namespace (and with it mounts and the
/// network stack's setup calls), io_uring and bpf and perf are a large and
/// recently buggy surface, userfaultfd and the key ring have been used to win
/// races. A converter reads a file and writes a file; it needs none of them.
/// `ai-convert@.service` has the same by `RestrictNamespaces=` and
/// `SystemCallFilter=`; this is the backend's half.
///
/// Two ways to refuse: `EPERM` for what a converter has no use for, and
/// `ENOSYS` for `clone3`, whose flags a filter cannot see (they are in a
/// struct): libc falls back to `clone`, whose flags it can. A deny list, not
/// an allow list: the converters are ffmpeg with every codec, ImageMagick with
/// its delegates, LibreOffice and a Python, and an allow list that missed one
/// call would fail them in the field.
pub(crate) mod seccomp {
    use std::io;
    use std::sync::OnceLock;

    /// `AUDIT_ARCH_*` of the architecture this is built for.
    #[cfg(target_arch = "x86_64")]
    const AUDIT_ARCH: u32 = 0xC000_003E;
    #[cfg(target_arch = "aarch64")]
    const AUDIT_ARCH: u32 = 0xC000_00B7;

    /// `struct seccomp_data`: where the number, the architecture and the
    /// first argument (its low half, little-endian) are.
    const OFFSET_NR: u32 = 0;
    const OFFSET_ARCH: u32 = 4;
    const OFFSET_ARG0: u32 = 16;

    /// Calls refused with `EPERM`, whatever the arguments.
    const DENIED: &[libc::c_long] = &[
        libc::SYS_setns,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_userfaultfd,
        libc::SYS_kexec_load,
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_pivot_root,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        libc::SYS_reboot,
        libc::SYS_open_by_handle_at,
        libc::SYS_mount_setattr,
        libc::SYS_move_mount,
        libc::SYS_open_tree,
        libc::SYS_fsopen,
        libc::SYS_fsconfig,
        libc::SYS_fsmount,
        libc::SYS_fspick,
    ];

    /// Calls refused with `EPERM` when the first argument has
    /// `CLONE_NEWUSER`: `clone` and `unshare`.
    const NO_USER_NAMESPACE: &[libc::c_long] = &[libc::SYS_clone, libc::SYS_unshare];

    #[derive(Clone, Copy)]
    enum Label {
        Allow,
        Deny,
        NoSys,
        UserNamespace,
    }

    /// One instruction, jumps by label until the layout is known.
    enum Step {
        Load(u32),
        /// Equal: skip this many instructions; not equal: the next.
        EqualsSkip(u32, u8),
        EqualsOr(u32, Label),
        BitSet(u32, Label),
        Jump(Label),
        Return(u32),
    }

    fn assemble(steps: &[Step], at: impl Fn(Label) -> usize) -> Vec<libc::sock_filter> {
        let code = |op: u32| op as u16;
        steps
            .iter()
            .enumerate()
            .map(|(index, step)| match step {
                Step::Load(offset) => libc::sock_filter { code: code(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS), jt: 0, jf: 0, k: *offset },
                Step::Return(value) => libc::sock_filter { code: code(libc::BPF_RET | libc::BPF_K), jt: 0, jf: 0, k: *value },
                Step::Jump(label) => libc::sock_filter { code: code(libc::BPF_JMP /* | BPF_JA, which is 0 */), jt: 0, jf: 0, k: (at(*label) - index - 1) as u32 },
                Step::EqualsSkip(value, skip) => libc::sock_filter {
                    code: code(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K),
                    jt: *skip,
                    jf: 0,
                    k: *value,
                },
                Step::EqualsOr(value, label) => libc::sock_filter {
                    code: code(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K),
                    jt: (at(*label) - index - 1) as u8,
                    jf: 0,
                    k: *value,
                },
                Step::BitSet(mask, label) => libc::sock_filter {
                    code: code(libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K),
                    jt: (at(*label) - index - 1) as u8,
                    jf: 0,
                    k: *mask,
                },
            })
            .collect()
    }

    /// The program: a wrong architecture is refused, then the calls above.
    pub(crate) fn program() -> Vec<libc::sock_filter> {
        let eperm = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;
        let enosys = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
        let mut steps = vec![
            // Not this architecture (a 32-bit call on a 64-bit kernel numbers
            // them differently): refused, the numbers below are not its.
            Step::Load(OFFSET_ARCH),
            Step::EqualsSkip(AUDIT_ARCH, 1),
            Step::Return(eperm),
            Step::Load(OFFSET_NR),
        ];
        // x32 calls on x86-64 have this bit in the number.
        #[cfg(target_arch = "x86_64")]
        steps.push(Step::BitSet(0x4000_0000, Label::Deny));
        for &call in NO_USER_NAMESPACE {
            steps.push(Step::EqualsOr(call as u32, Label::UserNamespace));
        }
        steps.push(Step::EqualsOr(libc::SYS_clone3 as u32, Label::NoSys));
        for &call in DENIED {
            steps.push(Step::EqualsOr(call as u32, Label::Deny));
        }
        steps.push(Step::Jump(Label::Allow));
        // The first argument of `clone` and `unshare`: a new user namespace
        // is refused, the rest is as the process asked.
        let user_namespace = steps.len();
        steps.push(Step::Load(OFFSET_ARG0));
        steps.push(Step::BitSet(libc::CLONE_NEWUSER as u32, Label::Deny));
        steps.push(Step::Jump(Label::Allow));
        let deny = steps.len();
        steps.push(Step::Return(eperm));
        let no_sys = steps.len();
        steps.push(Step::Return(enosys));
        let allow = steps.len();
        steps.push(Step::Return(libc::SECCOMP_RET_ALLOW));
        assemble(&steps, |label| match label {
            Label::Allow => allow,
            Label::Deny => deny,
            Label::NoSys => no_sys,
            Label::UserNamespace => user_namespace,
        })
    }

    /// The program, made once and kept: the child that installs it may make
    /// system calls only, so it is built before the fork.
    pub(crate) fn filter() -> &'static [libc::sock_filter] {
        static PROGRAM: OnceLock<Vec<libc::sock_filter>> = OnceLock::new();
        PROGRAM.get_or_init(program)
    }

    /// In the child, after `no_new_privs`: refuse these calls for the rest of
    /// its life, and its children's. System calls only.
    pub(crate) fn install(program: &[libc::sock_filter]) -> io::Result<()> {
        let fprog = libc::sock_fprog { len: program.len() as u16, filter: program.as_ptr() as *mut libc::sock_filter };
        // SAFETY: prctl reads the program given, which lives through the call.
        let done = unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER as libc::c_ulong, &fprog as *const libc::sock_fprog as libc::c_ulong) };
        if done == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backends(json: serde_json::Value) -> Vec<BackendConfig> {
        serde_json::from_value(json).unwrap()
    }

    /// The places under `/run` are made again in the covered `/run`, parent first and each once;
    /// what is not under it is not made (A3 of chat-product-split-2026-11-07.md).
    #[test]
    fn the_places_under_run_are_made_again_in_the_covered_run() {
        let places = ["/tmp", "/run/lock", "/run/lock/inner", "/run/screen", "/dev/shm", "/run/lock"].map(PathBuf::from);
        let made: Vec<String> = run_dirs_for(places.iter().map(PathBuf::as_path)).iter().map(|dir| dir.to_str().unwrap().to_string()).collect();
        assert_eq!(made, ["/run/lock", "/run/lock/inner", "/run/screen"]);
        assert!(run_dirs_for(std::iter::empty()).is_empty());
    }

    /// The workspaces' directory is what the setup makes (`setup/constants.json`), and a converter
    /// needs it: it is never covered, nor is a directory that holds it, whatever the configuration
    /// says to hide. `NEEDED` is a constant, so this is what keeps it the file's value.
    #[test]
    fn the_workspaces_of_the_constants_are_never_covered() {
        let workspaces = PathBuf::from(&crate::setup_constants::get().converter_workspaces);
        assert!(NEEDED.contains(&workspaces.to_str().unwrap()), "{} is not in NEEDED", workspaces.display());
        assert!(!may_cover(&workspaces, None));
        assert!(!may_cover(workspaces.parent().unwrap(), None));
        assert!(!may_cover(&workspaces.join("inside"), None));
    }

    /// What the admin put outside the data directory is covered too: an fs
    /// backend's directory, the pools, a Google cache, and the databases
    /// with the files SQLite keeps beside them.
    #[test]
    fn the_storage_the_admin_set_is_covered() {
        let backends = backends(serde_json::json!([
            {"name": "files", "backend_type": "fs", "path": "/srv/files"},
            {"name": "objects", "backend_type": "object",
             "storage_pools": [{"path": "/srv/pool-a", "group": "a"}, {"path": "/srv/pool-b", "group": "b"}]},
            {"name": "drive", "backend_type": "gdrive", "google_cache_dir": "/srv/drive-cache"},
            {"name": "inside the system", "backend_type": "fs", "path": "/usr/share/docs"},
            {"name": "relative", "backend_type": "fs", "path": "relative/dir"},
        ]));
        let databases = [PathBuf::from("/etc/rag/settings.db"), PathBuf::from("/srv/meta/metadata.db"), PathBuf::from("relative.db")];
        let hidden = hidden_for("/mnt/app", Some(Path::new("/srv/app-data")), &backends, &databases);
        let dirs: Vec<&str> = hidden.dirs.iter().map(|dir| dir.to_str().unwrap()).collect();
        assert_eq!(dirs[0], "/mnt", "the parents come first: {dirs:?}");
        for expected in ["/srv/app-data", "/srv/files", "/srv/pool-a", "/srv/pool-b", "/srv/drive-cache"] {
            assert!(dirs.contains(&expected), "{expected} in {dirs:?}");
        }
        assert!(!dirs.contains(&"/usr/share/docs") && !dirs.contains(&"relative/dir"), "{dirs:?}");
        let files: Vec<&str> = hidden.files.iter().map(|file| file.to_str().unwrap()).collect();
        for expected in [
            "/srv/meta/metadata.db",
            "/srv/meta/metadata.db-wal",
            "/srv/meta/metadata.db-shm",
            "/srv/meta/metadata.db-journal",
            "/etc/rag/settings.db",
            "/etc/rag/settings.db-wal",
        ] {
            assert!(files.contains(&expected), "{expected} in {files:?}");
        }
        assert!(!files.iter().any(|file| file.starts_with("relative")), "{files:?}");
    }

    /// A process that is told where its data is by its own configuration (AI-Router)
    /// covers that directory and nothing else: no mount, no pool, no database
    /// of the backend's, and not what `AI_ROUTER_DATA_DIR` says.
    #[test]
    fn a_data_directory_given_by_the_caller_is_the_only_one_covered() {
        let covered = hide_data_dir_from_converters(Path::new("/srv/ai-router"), &[]);
        let hidden = HIDDEN.read().unwrap().clone();
        assert_eq!(hidden.dirs, vec![PathBuf::from("/srv/ai-router")]);
        assert_eq!(covered, hidden.dirs);
        assert!(hidden.files.is_empty(), "{:?}", hidden.files);
        hide_data_dir_from_converters(Path::new("/usr/lib/not-covered"), &[]);
        assert!(HIDDEN.read().unwrap().dirs.is_empty(), "a place the converters need is not covered (may_cover)");

        // The places the configuration adds are covered with the data directory (the
        // storage of the app beside AI-Router), the ones a converter needs or
        // that are not plain paths are not, and what is covered is what is returned.
        // (In this test: the covering is the process's, which tests run side by side.)
        let also = vec![PathBuf::from("/mnt"), PathBuf::from("/srv/app-data"), PathBuf::from("/usr/share"), PathBuf::from("relative/dir"), PathBuf::from("/srv/../etc"), PathBuf::from("/srv/app-data")];
        let covered = hide_data_dir_from_converters(Path::new("/var/lib/ai-router"), &also);
        let expected: std::collections::BTreeSet<PathBuf> = ["/mnt", "/srv/app-data", "/var/lib/ai-router"].iter().map(PathBuf::from).collect();
        assert_eq!(covered.iter().cloned().collect::<std::collections::BTreeSet<_>>(), expected, "{covered:?}");
        assert_eq!(covered.len(), 3, "a place named twice is covered once: {covered:?}");
        assert_eq!(HIDDEN.read().unwrap().dirs, covered);
        *HIDDEN.write().unwrap() = Hidden::default();
    }

    /// A directory that holds a program a converter is set to run (the
    /// upscaler) is left visible.
    #[test]
    fn a_directory_holding_the_converters_own_program_is_not_covered() {
        let workspace = Path::new("/var/lib/ai-convert/w");
        let hidden = Hidden {
            dirs: vec!["/srv/data".into(), "/srv/other".into()],
            files: vec![],
            keep: vec!["/srv/data/tools/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan".into()],
        };
        let Some(plan) = with_test_view(hidden, vec![], || MountPlan::for_workspace(workspace)) else {
            crate::converter::skipped("no mount namespace can be made here (not root, or a container that forbids it)");
            return;
        };
        let covered: Vec<String> = plan.cover_dirs.iter().map(|dir| dir.to_string_lossy().to_string()).collect();
        assert_eq!(covered, vec!["/srv/other".to_string()]);
    }

    /// SE-39: what is found is the directories anyone may write, at any depth
    /// the search goes to, and not the ones that are not, nor the workspace's,
    /// nor the places'; and a search that hits its limit still returns what it
    /// found, the shallow ones first, rather than nothing.
    #[test]
    fn a_world_writable_directory_is_found_wherever_the_search_reaches() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("ai-router-sandbox-ww-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let make = |relative: &str, mode: u32| {
            let dir = root.join(relative);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            dir
        };
        make("", 0o755);
        make("quiet", 0o755);
        let lock = make("lock", 0o1777);
        let deep = make("a/b/shared", 0o1777);
        make("a/b/private", 0o755);
        let too_deep = make("a/b/c/shared", 0o1777);
        let inside_workspace = make("work/ipc", 0o1777);
        let place = make("place/ipc", 0o1777);
        let roots = vec![root.clone()];
        let workspace = root.join("work");
        let places = vec![root.join("place")];

        let found = world_writable_dirs_in(&roots, &workspace, &places, 4096);
        assert_eq!(found, vec![deep.clone(), lock.clone()], "{found:?}");
        for left in [&too_deep, &inside_workspace, &place] {
            assert!(!found.contains(left), "{} in {found:?}", left.display());
        }
        // A world-writable directory is not looked into: what is under it goes with it.
        make("lock/inner", 0o1777);
        assert_eq!(world_writable_dirs_in(&roots, &workspace, &places, 4096), found);

        // The limit: breadth first, so the shallow one is found before the entries run out.
        let limited = world_writable_dirs_in(&roots, &workspace, &places, 6);
        assert!(limited.contains(&lock), "{limited:?}");
        assert!(!limited.contains(&deep), "{limited:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// SE-39: on this host, anything found under `/run` or `/dev` is
    /// world-writable and is not one with its own treatment, and `/run/lock`,
    /// when it is, is among them.
    #[test]
    fn the_world_writable_directories_are_found_but_not_the_ones_with_their_own_treatment() {
        use std::os::unix::fs::MetadataExt;
        let places = scratch_places();
        let found = world_writable_dirs(Path::new("/var/lib/ai-convert/w"), &places);
        for dir in &found {
            assert!(dir.starts_with("/run") || dir.starts_with("/dev"), "{}", dir.display());
            assert!(!places.iter().any(|place| dir.starts_with(place)) && dir != Path::new("/dev/mqueue"), "{}", dir.display());
            if let Ok(metadata) = std::fs::symlink_metadata(dir) {
                assert!(metadata.mode() & 0o002 != 0, "{} is not world-writable", dir.display());
            }
        }
        if let Ok(metadata) = std::fs::symlink_metadata("/run/lock") {
            if metadata.is_dir() && metadata.mode() & 0o002 != 0 && !places.iter().any(|place| Path::new("/run/lock").starts_with(place)) {
                assert!(found.contains(&PathBuf::from("/run/lock")), "{found:?}");
            }
        }
        // What the workspace is, holds or lies in is left alone.
        let elsewhere = world_writable_dirs(Path::new("/run"), &places);
        assert!(elsewhere.iter().all(|dir| !dir.starts_with("/run")), "{elsewhere:?}");
    }

    /// The workspace's own directory is never covered, whatever is asked.
    #[test]
    fn the_workspace_is_never_covered() {
        assert!(!may_cover(Path::new("/var/lib"), Some(Path::new("/var/lib/ai-convert/ai-convert-1"))));
        assert!(!may_cover(Path::new("/var/lib/ai-convert"), Some(Path::new("/var/lib/ai-convert/ai-convert-1"))));
        assert!(may_cover(Path::new("/srv/data"), Some(Path::new("/var/lib/ai-convert/ai-convert-1"))));
        assert!(!may_cover(Path::new("/srv/../usr"), None));
        assert!(!may_cover(Path::new("/"), None));
    }
}
