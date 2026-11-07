//! Temporary files and directories that clean up after themselves, and where
//! they go (audit stage 11).

use std::path::{Path, PathBuf};

/// A temporary file or directory, removed when this is dropped — on every
/// return path, error and cancellation included. The four guards that did
/// this each on their own (and the places that did not) now use this.
#[derive(Debug)]
pub struct ScratchPath {
    path: PathBuf,
}

impl ScratchPath {
    /// Take charge of `path` (which need not exist yet).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// A fresh, empty directory `<prefix>-<uuid>` under `parent`.
    pub fn directory_in(parent: &Path, prefix: &str) -> std::io::Result<Self> {
        let path = parent.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop guarding: the path stays, and is the caller's.
    pub fn keep(mut self) -> PathBuf {
        std::mem::take(&mut self.path)
    }
}

impl AsRef<Path> for ScratchPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchPath {
    fn drop(&mut self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.is_dir() => {
                let _ = std::fs::remove_dir_all(&self.path);
            }
            Ok(_) => {
                let _ = std::fs::remove_file(&self.path);
            }
            Err(_) => {}
        }
    }
}

/// Makes `dir` this process's own: a directory (not a symlink) owned by it,
/// mode 0700, below directories nobody else may rename it out of (owned by
/// root or this process; writable by others only when sticky, as /tmp is).
/// One someone else made first, or one reached through theirs, is refused
/// (security-review-fixes-2026-10-06.md SR-46, security-review-2026-10-07.md SC-21).
pub fn prepare_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    // SAFETY: geteuid takes nothing and cannot fail.
    let own_uid = unsafe { libc::geteuid() };
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != own_uid {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} is not a directory of this process's own", dir.display()),
        ));
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    for ancestor in dir.ancestors().skip(1).filter(|path| !path.as_os_str().is_empty()) {
        let meta = std::fs::metadata(ancestor)?;
        let writable_by_others = meta.mode() & 0o022 != 0;
        let sticky = meta.mode() & 0o1000 != 0;
        if (meta.uid() != 0 && meta.uid() != own_uid) || (writable_by_others && !sticky) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} is below {}, which others may change", dir.display(), ancestor.display()),
            ));
        }
    }
    Ok(())
}

/// The working directory for scratch files of one `kind`
/// (`$AI_ROUTER_DATA_DIR/tmp/<kind>`), created on first use.
///
/// On the data disk, not in `/tmp`: that is a RAM-backed tmpfs in the
/// containers setup creates, where a large video's conversion, a whisper
/// upload or an upscale's tiles held memory until they were deleted (PA-103).
/// Without `AI_ROUTER_DATA_DIR` (tests, bare runs) it falls back to the temp dir.
pub fn work_dir(kind: &str) -> PathBuf {
    let root = crate::data_dir::configured()
        .map(|data| data.join("tmp"))
        .unwrap_or_else(|| std::env::temp_dir().join("ai-router-work"));
    let dir = root.join(kind);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Empty `kind`'s working directory: at startup, whatever is there was left
/// by a run that ended without cleaning up. Only the process that owns the
/// kind calls this.
pub fn clear_work_dir(kind: &str) {
    let dir = work_dir(kind);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            drop(ScratchPath::new(entry.path()));
        }
    }
}

/// Bytes free to an unprivileged writer on the filesystem holding `path`.
// statvfs's fields are u64 on 64-bit Linux and narrower on other targets.
#[allow(clippy::unnecessary_cast)]
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid NUL-terminated path and a zeroed out-parameter.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    Some(stat.f_bavail as u64 * stat.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scratch_path_goes_when_dropped_unless_kept() {
        let dir = ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-scratch-test").unwrap();
        let inside = dir.path().join("file");
        std::fs::write(&inside, b"x").unwrap();
        let path = dir.path().to_path_buf();
        drop(dir);
        assert!(!path.exists());

        let file = ScratchPath::new(std::env::temp_dir().join(format!("ai-router-scratch-{}", uuid::Uuid::new_v4())));
        std::fs::write(file.path(), b"x").unwrap();
        let kept = file.keep();
        assert!(kept.exists());
        std::fs::remove_file(kept).unwrap();
        // A path that never came to be is fine.
        drop(ScratchPath::new("/nonexistent/ai-router-scratch"));
    }
}
