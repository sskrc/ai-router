//! A run's directory and the workspace in it, and what the run left there
//! (chat-code-execution-2026-09-24.md; moved here from the harness's
//! `code_sandbox.rs` in K2, chat-product-split-k2-2026-11-08.md).
//!
//! The workspace is a tmpfs of its own with a size and a file count, so the run
//! cannot fill the host's disk or memory through its one writable mount
//! (security-review-2026-10-06.md SR-27). The broker writes the code and the
//! inputs into it before the container starts, and reads the outputs back once
//! the container is gone; it runs as root, so the reading never follows a link
//! the run left, and never waits on a FIFO.

use crate::wire::{safe_file_name, ENTRYPOINT};
use std::path::{Path, PathBuf};

pub const MIB: u64 = 1024 * 1024;

/// The uid and gid the code runs as (`nobody`), and the workspace's owner.
pub const SANDBOX_UID: u32 = 65534;

/// Files the run may create in the workspace besides its inputs. A run writes a
/// handful; the cap keeps empty files from standing in for bytes.
pub const WORKSPACE_FILES: u64 = 1024;

/// A run's directory, removed when dropped.
pub struct RunDirectory(pub PathBuf);

impl Drop for RunDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One run's directory and the workspace in it, unmounted and removed when
/// dropped.
pub struct Workspace {
    /// What the container mounts as `/workspace`.
    pub dir: PathBuf,
    /// The names the inputs were given there.
    pub input_names: Vec<String>,
    pub mounted: bool,
    /// Removes the run directory; a field, so it goes after `drop` unmounts.
    pub _directory: RunDirectory,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.mounted {
            unmount(&self.dir);
        }
    }
}

/// `<base>/<name>` (`name` is the broker's `prefix`, `wire::RUN_PREFIX`, and the
/// run's id), root's alone, with the workspace in it holding the code and the
/// inputs.
///
/// The run directory is 0700: the inputs are copies of files only the asking
/// user may read. Docker binds the workspace itself, so the container never goes
/// through the run directory (security-review-2026-10-06.md SR-70).
///
/// The workspace is a tmpfs of its own, room for the code and the inputs plus
/// `writable_bytes` and [`WORKSPACE_FILES`] files. Where it cannot be mounted
/// (not root), there is no run. `inputs` are named by plain names the broker
/// checked (`wire::plain_name`); one that is still not is refused here too.
pub fn prepare(base: &Path, prefix: &str, name: &str, code: &[u8], inputs: &[(String, Vec<u8>)], writable_bytes: u64) -> Result<Workspace, String> {
    if !name.starts_with(prefix) || safe_file_name(name).as_deref() != Some(name) {
        return Err(format!("{name:?} is not a run's name"));
    }
    // Inputs sit in the same directory the code runs in, and the outputs land
    // there too: a model writes `pd.read_csv("売上.csv")` and
    // `plt.savefig("chart.png")` with bare names, and only one of the two can be
    // right when there are two directories.
    if let Some((bad, _)) = inputs.iter().find(|(input, _)| !crate::wire::plain_name(input)) {
        return Err(format!("{bad:?} is not a plain file name"));
    }
    let root = base.join(name);
    let dir = root.join("workspace");
    // Not `create_dir_all`: the name is fresh, and one already there is not ours.
    create_private_dir(&root).map_err(|error| format!("the run's directory: {error}"))?;
    let directory = RunDirectory(root);
    std::fs::create_dir(&dir).map_err(|error| format!("the run's workspace: {error}"))?;
    let mut workspace = Workspace { dir, input_names: Vec::new(), mounted: false, _directory: directory };

    let size = writable_bytes + in_pages(code.len()) + inputs.iter().map(|(_, bytes)| in_pages(bytes.len())).sum::<u64>();
    let files = WORKSPACE_FILES + inputs.len() as u64 + 1;
    mount_workspace(&workspace.dir, size, files).map_err(|error| format!("the run's workspace (a tmpfs of its size): {error}"))?;
    workspace.mounted = true;

    write_for_sandbox(&workspace.dir.join(ENTRYPOINT), code).map_err(|error| format!("the code: {error}"))?;
    for (name, bytes) in inputs {
        write_for_sandbox(&workspace.dir.join(name), bytes).map_err(|error| format!("the input {name:?}: {error}"))?;
        workspace.input_names.push(name.clone());
    }
    Ok(workspace)
}

/// Write a new file the container reads, and open it to the container's uid.
///
/// The broker's unit runs with `UMask=0077`, so a plain write leaves the file
/// 0600, root's alone, and the run as 65534 could not read its own code. The
/// mode is set after the write: a mode given at creation is narrowed by the
/// umask (security-review-2026-10-06.md SR-16). No one else gets to the file: the
/// workspace is the container's 0700 mount, inside the run directory that is
/// root's alone. A file already there, or a link, is not written through.
pub fn write_for_sandbox(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    file.write_all(bytes)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o644))
}

/// `len` bytes as tmpfs counts them: whole pages.
pub fn in_pages(len: usize) -> u64 {
    // SAFETY: no arguments; returns -1 only for an unknown name.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    (len as u64).div_ceil(page) * page
}

/// Mount a tmpfs of `size` bytes and `files` inodes on `dir`, owned by the
/// sandbox's uid and closed to everyone else. Nothing in it runs: the code is
/// read by `python3`, not executed.
pub fn mount_workspace(dir: &Path, size: u64, files: u64) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let target = std::ffi::CString::new(dir.as_os_str().as_bytes()).map_err(std::io::Error::other)?;
    let options = std::ffi::CString::new(format!("size={size},nr_inodes={files},mode=0700,uid={SANDBOX_UID},gid={SANDBOX_UID}")).map_err(std::io::Error::other)?;
    let flags = libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
    // SAFETY: NUL-terminated strings that outlive the call; tmpfs reads its
    // options as a string and has no source device.
    let result = unsafe { libc::mount(c"ai-chat-code-sandbox".as_ptr(), target.as_ptr(), c"tmpfs".as_ptr(), flags, options.as_ptr().cast()) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Lazily: a container still holding its bind (a stopped run whose removal is
/// under way) keeps its view until it goes, and the memory goes with it.
pub fn unmount(dir: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(target) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: a NUL-terminated path.
    if unsafe { libc::umount2(target.as_ptr(), libc::MNT_DETACH) } != 0 {
        tracing::warn!(dir = %dir.display(), error = %std::io::Error::last_os_error(), "a run's workspace could not be unmounted");
    }
}

/// The run directories under `base` (their names start with `prefix`, the
/// broker's `wire::RUN_PREFIX`) that are this process's user's (root's) and of no
/// run going on now (`active`, asked of each one as it is found: a run is active
/// before its directory is made), their workspaces unmounted, removed. What is not
/// a run's directory, or another user's, stays.
pub fn sweep_run_directories(base: &Path, prefix: &str, active: impl Fn(&str) -> bool) -> usize {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(base) else {
        return 0;
    };
    // SAFETY: geteuid takes nothing and cannot fail.
    let own = unsafe { libc::geteuid() };
    let mut swept = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(prefix) || active(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_dir() || meta.uid() != own {
            continue;
        }
        let workspace = path.join("workspace");
        // A mount point sits on another device than its directory.
        if std::fs::symlink_metadata(&workspace).is_ok_and(|inner| inner.dev() != meta.dev()) {
            unmount(&workspace);
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            swept += 1;
        }
    }
    swept
}

/// What the run left, and how many files were left out. The order is the
/// directory's own, sorted so the same run gives the same answer twice.
///
/// The script and the files that were handed in are not results: returning them
/// would show the user their own CSV back as a new artefact. A run that means to
/// hand back a changed input saves it under a new name.
pub fn collect_outputs(work_dir: &Path, input_names: &[String], max_files: u64, max_bytes: u64) -> (Vec<(String, Vec<u8>)>, u64) {
    let Ok(entries) = std::fs::read_dir(work_dir) else {
        return (Vec::new(), 0);
    };
    // The run could write anything into this directory -- a symlink to a host
    // file among it -- and the collection runs as root. `file_type()` does not
    // follow links, so only regular files are considered; `read_regular_file_capped`
    // checks again on the opened handle.
    let mut files: Vec<PathBuf> = entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file())).map(|entry| entry.path()).collect();
    files.sort();

    let mut outputs = Vec::new();
    let mut dropped = 0u64;
    let mut total: u64 = 0;
    for path in files {
        let Some(name) = path.file_name().and_then(|name| name.to_str()).and_then(safe_file_name) else {
            dropped += 1;
            continue;
        };
        if name == ENTRYPOINT || input_names.contains(&name) {
            continue;
        }
        if outputs.len() as u64 >= max_files {
            dropped += 1;
            continue;
        }
        let Some(bytes) = read_regular_file_capped(&path, max_bytes.saturating_sub(total)) else {
            dropped += 1;
            continue;
        };
        if bytes.is_empty() {
            dropped += 1;
            continue;
        }
        total = total.saturating_add(bytes.len() as u64);
        outputs.push((name, bytes));
    }
    (outputs, dropped)
}

/// The file's bytes if `path` is -- at the moment it is opened, not when it was
/// listed -- a regular file of at most `cap` bytes. `O_NOFOLLOW` refuses a
/// symlink swapped in after the listing and `O_NONBLOCK` keeps a FIFO from
/// hanging the open; the length is taken from the open handle and the read
/// itself stops at `cap + 1`, so neither a lie nor a growing file gets past it.
pub fn read_regular_file_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(cap.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

/// A new directory only its owner can enter, closed from the moment it exists
/// (the umask can only take bits away from 0700).
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}
