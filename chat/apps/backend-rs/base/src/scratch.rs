//! Temporary files and directories that clean up after themselves (the copy's
//! source is `core/src/scratch.rs` of AI-Router's `ai-router-core`; its working
//! directories under an app's data directory did not come: the chat's tools write
//! in the place of their turn's files, `turns::ports::TurnFiles::scratch`).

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

#[cfg(test)]
mod tests {
    use super::*;

    // The same test, with the same body, is AI-Router's (`guards.rs` holds it to
    // its fingerprint).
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

    /// A directory is removed with what is in it; a link is removed as a link,
    /// never what it leads to.
    #[test]
    fn a_scratch_path_removes_a_link_and_not_what_it_leads_to() {
        let outside = ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-scratch-outside").unwrap();
        std::fs::write(outside.path().join("kept"), b"x").unwrap();
        let link = std::env::temp_dir().join(format!("ai-chat-scratch-link-{}", uuid::Uuid::new_v4()));
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        drop(ScratchPath::new(&link));
        assert!(std::fs::symlink_metadata(&link).is_err(), "the link is gone");
        assert!(outside.path().join("kept").exists(), "what it led to is not");
    }
}
