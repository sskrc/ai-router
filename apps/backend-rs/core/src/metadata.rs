use crate::inode::{Acl, Inode};
use serde::{Deserialize, Serialize};

pub const ROOT_INODE: u64 = 1;

/// What a share was made on.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareTarget {
    /// A file or folder of the tree, and everything below a folder.
    Tree(u64),
    /// One of its creator's photo albums: the photos it lists, wherever in
    /// the tree they are.
    Album(i64),
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Share {
    pub token: String,
    pub target: ShareTarget,
    pub password_hash: Option<String>,
    pub expires_at: Option<u64>, // UNIX timestamp in seconds
    pub created_at: u64,
    pub created_by: u32,
    #[serde(default)]
    pub allow_write: bool,
    #[serde(default)]
    pub allow_photo_mode: bool,
}

impl Share {
    /// The inode the share was made on; `None` for an album's.
    pub fn tree_root(&self) -> Option<u64> {
        match self.target {
            ShareTarget::Tree(ino) => Some(ino),
            ShareTarget::Album(_) => None,
        }
    }

    /// The album the share was made on; `None` for a file's or a folder's.
    pub fn album(&self) -> Option<i64> {
        match self.target {
            ShareTarget::Album(album_id) => Some(album_id),
            ShareTarget::Tree(_) => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PublishedPage {
    pub slug: String,
    pub inode_id: u64,
    pub is_dir: bool,
    pub owner_uid: u32,
    pub password_hash: Option<String>,
    pub expires_at: Option<u64>,
}

/// One name inside a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub ino: u64,
}

/// What `unlink_child_if` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlinkOutcome {
    /// The name is gone. `last_name` is whether no other name points at the
    /// inode any more, counted in the step that removed the name: the caller
    /// removes the inode (and its data) only then.
    Removed { last_name: bool },
    /// `name` is missing, or points at another inode than the caller
    /// authorized. Nothing changed.
    NameChanged,
    /// The inode is a directory that has entries. Nothing changed.
    NotEmpty,
}

/// What `remove_empty_directory` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveDirOutcome {
    /// The name and the directory are gone.
    Removed,
    /// `name` is missing, or points at another inode than the caller
    /// authorized. Nothing changed.
    NameChanged,
    /// The inode is not a directory. Nothing changed.
    NotADirectory,
    /// The directory has entries. Nothing changed.
    NotEmpty,
}

/// The name a `rename_entry_if` put out of the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplacedName {
    pub ino: u64,
    /// As in [`UnlinkOutcome::Removed`]; always true for a directory. False
    /// for a backend that replaced the name in the move itself (a local file
    /// system): what it kept of the entry is gone already, and the caller
    /// removes nothing.
    pub last_name: bool,
}

/// What `rename_entry_if` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameOutcome {
    Renamed { replaced: Option<ReplacedName> },
    /// The old name is missing, or points at another inode than the caller
    /// authorized. Nothing changed.
    NameChanged,
    /// The new name is held by something the caller did not say it replaces.
    /// Nothing changed.
    TargetTaken,
    /// The directory the caller meant to replace has entries. Nothing changed.
    TargetNotEmpty,
    /// A folder moved there would put a folder of its tree at a path longer
    /// than [`crate::names::MAX_PATH_BYTES`] (SE-54). Nothing changed.
    PathTooLong,
}

/// A file somewhere below a directory, as `list_descendant_files` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescendantFile {
    pub ino: u64,
    /// Absolute virtual path (one of them, for a hard-linked file).
    pub path: String,
    pub file_uuid: String,
}

/// One row of `rag_index_state`: how a file was last indexed, and from which
/// content version.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RagIndexState {
    pub status: String,
    pub indexed_version: u64,
    /// Its video frame captions came from an even spacing and the photo
    /// index now has the scenes: not current, though the bytes are.
    #[serde(default)]
    pub frames_superseded: bool,
    /// The model stages (`caption`, `ocr`, `transcription`) the run was
    /// asked for but had no row to run on: stale once a row serves one
    /// (ai-feature-availability-2026-10-27.md).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unserved: Vec<String>,
}

/// `path` below the folder path `dir_path`, with no leading `/`: `None` when
/// it is not below it (the folder itself, a sibling whose name only begins the
/// same way, or a path elsewhere).
pub fn strip_dir_prefix(path: &str, dir_path: &str) -> Option<String> {
    let dir_path = dir_path.trim_end_matches('/');
    let below = if dir_path.is_empty() {
        path.strip_prefix('/')?
    } else {
        path.strip_prefix(dir_path)?.strip_prefix('/')?
    };
    (!below.is_empty()).then(|| below.to_string())
}

/// The columns of one inode to change, and only those: every column left
/// `None` keeps whatever the row holds at the moment of the write. Writing a
/// whole `Inode` read earlier put back, from that stale copy, whatever other
/// writers had changed in between — a revoked ACL, a newer size (PA-86).
#[derive(Debug, Clone, Default)]
pub struct InodeUpdate {
    pub size: Option<u64>,
    pub mode: Option<u32>,
    pub owner_uid: Option<u32>,
    pub owner_gid: Option<u32>,
    pub atime: Option<std::time::SystemTime>,
    pub mtime: Option<std::time::SystemTime>,
    pub ctime: Option<std::time::SystemTime>,
    pub crtime: Option<std::time::SystemTime>,
    /// Replaces the whole ACL (entries and the inherit flags).
    pub acl: Option<Acl>,
    /// Extended attributes to set; the others stay.
    pub set_xattrs: Vec<(String, Vec<u8>)>,
    /// Extended attributes to remove; the others stay.
    pub remove_xattrs: Vec<String>,
    /// The content was written: `content_version` goes up by one.
    pub new_content: bool,
}

impl InodeUpdate {
    /// Size, mtime and ctime, as a write of new content changes them, and
    /// the next content version.
    pub fn content_written(size: Option<u64>, at: std::time::SystemTime) -> Self {
        Self {
            mtime: Some(at),
            ..Self::content_rewritten(size, at)
        }
    }

    /// [`Self::content_written`] keeping the mtime: a rewrite that leaves
    /// the file's date where it was (an EXIF rotation).
    pub fn content_rewritten(size: Option<u64>, at: std::time::SystemTime) -> Self {
        Self {
            size,
            ctime: Some(at),
            new_content: true,
            ..Self::default()
        }
    }

    /// The xattr changes that turn `before` into `after`.
    pub fn xattrs_between(before: &Inode, after: &Inode) -> Self {
        let set_xattrs = after
            .xattrs
            .iter()
            .filter(|(name, value)| before.xattrs.get(*name) != Some(*value))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let remove_xattrs = before
            .xattrs
            .keys()
            .filter(|name| !after.xattrs.contains_key(*name))
            .cloned()
            .collect();
        Self { set_xattrs, remove_xattrs, ..Self::default() }
    }

    /// Applies the update to a copy of the inode (for stores without
    /// columns to update one by one).
    pub fn apply_to(&self, inode: &mut Inode) {
        if let Some(size) = self.size {
            inode.size = size;
        }
        if let Some(mode) = self.mode {
            inode.mode = mode;
        }
        if let Some(uid) = self.owner_uid {
            inode.owner_uid = uid;
        }
        if let Some(gid) = self.owner_gid {
            inode.owner_gid = gid;
        }
        if let Some(atime) = self.atime {
            inode.atime = atime;
        }
        if let Some(mtime) = self.mtime {
            inode.mtime = mtime;
        }
        if let Some(ctime) = self.ctime {
            inode.ctime = ctime;
        }
        if let Some(crtime) = self.crtime {
            inode.crtime = crtime;
        }
        if let Some(acl) = &self.acl {
            inode.acl = acl.clone();
        }
        if self.new_content {
            inode.content_version += 1;
        }
        for (name, value) in &self.set_xattrs {
            inode.xattrs.insert(name.clone(), value.clone());
        }
        for name in &self.remove_xattrs {
            inode.xattrs.remove(name);
        }
    }
}

#[cfg(test)]
mod save_inode_sites {
    use crate::source_scan::{production_lines, rust_sources};

    /// PA-86: an existing inode is changed with `update_inode`; `save_inode`
    /// writes whole rows and stays for making inodes (and in the stores that
    /// implement it). A new call elsewhere is most likely a read-modify-write
    /// that undoes other writers' changes.
    #[test]
    fn save_inode_is_only_called_where_inodes_are_made() {
        const ALLOWED: &[&str] = &[
            // The tree, and the native store making a new inode.
            "src/storage/tree.rs",
            "src/storage/native.rs",
            "src/api/test_support.rs",
        ];
        // Built at runtime so this test's own source does not match.
        let needle = format!(".{}(", "save_inode");
        let mut hits = Vec::new();
        for (rel, path) in rust_sources() {
            if ALLOWED.contains(&rel.as_str()) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in production_lines(&text) {
                if line.contains(needle.as_str()) {
                    hits.push(format!("{rel}:{}", n + 1));
                }
            }
        }
        assert!(hits.is_empty(), "change existing inodes with update_inode, not save_inode: {hits:?}");
    }
    /// SE-19: a name is taken out, or moved, by an inode the caller
    /// authorized (`unlink_child_if`, `remove_empty_directory`,
    /// `rename_entry_if`), not by the name alone: the name can point at
    /// something else by the time it is acted on. The by-name forms stay for
    /// the stores that implement the others on top of them.
    #[test]
    fn names_are_taken_out_and_moved_only_as_an_authorized_inode() {
        const ALLOWED: &[&str] = &[
            "src/storage/tree.rs",
        ];
        // Built at runtime so this test's own source does not match.
        let needles = [format!(".{}(", "unlink_child"), format!(".{}(", "rename_entry")];
        let mut hits = Vec::new();
        for (rel, path) in rust_sources() {
            if ALLOWED.contains(&rel.as_str()) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in production_lines(&text) {
                if needles.iter().any(|needle| line.contains(needle.as_str())) {
                    hits.push(format!("{rel}:{}", n + 1));
                }
            }
        }
        assert!(
            hits.is_empty(),
            "use unlink_child_if / remove_empty_directory / rename_entry_if with the authorized inode: {hits:?}"
        );
    }
}
