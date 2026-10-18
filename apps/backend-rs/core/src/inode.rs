use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::SystemTime;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub enum Permission {
    Read,
    Write,
    Delete,
    Admin,   // Change Permissions
    Execute, // Traversal / Execution
}

impl Permission {
    /// Stable storage form (the `acls.permission` CHECK constraint lists
    /// exactly these values). Never derive this from `Debug`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Permission::Read => "read",
            Permission::Write => "write",
            Permission::Delete => "delete",
            Permission::Admin => "admin",
            Permission::Execute => "execute",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Permission::Read),
            "write" => Some(Permission::Write),
            "delete" => Some(Permission::Delete),
            "admin" => Some(Permission::Admin),
            "execute" => Some(Permission::Execute),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Acl {
    pub entries: HashMap<String, Vec<Permission>>, // "user_uid" -> [Permissions]
    pub inherit: bool,
    pub inherit_owner: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum FileKind {
    File,
    Directory,
    Symlink,
    NamedPipe,
    Socket,
}

/// One node of the tree.
///
/// The tree itself (which names live in which directory) is owned by the
/// metadata store's directory entries, not by this struct: use
/// `MetadataStore::readdir` / `lookup` / `link_child` / `unlink_child` /
/// `rename_entry`. `parent_id`, `name` and `nlink` are *derived* from those
/// entries when the inode is loaded (for a hard-linked file they describe its
/// first link) and are ignored by `save_inode`.
/// The native store's mount (`mounts` row 1): the tree's root and every
/// inode not under a mount of a host folder or a Drive.
pub const NATIVE_MOUNT: u64 = 1;

fn native_mount() -> u64 {
    NATIVE_MOUNT
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Inode {
    pub id: u64,
    /// Derived: parent of the first directory entry pointing at this inode
    /// (0 for the root and for inodes not linked anywhere).
    pub parent_id: u64,
    /// Derived: name of the first directory entry pointing at this inode.
    pub name: String,
    pub kind: FileKind,
    pub owner_uid: u32,
    pub owner_gid: u32,
    pub mode: u32,                    // Unix 9-bit permissions used by getattr
    pub acl: Acl,                     // New ACL field
    /// The inode's uuid (`inodes.uuid`): its name outside the tree (URLs,
    /// derivatives, vectors) and, for a file, its native blob's name
    /// `<pool>/<uuid>`. Set when the inode is made and never changed.
    pub file_uuid: String,
    pub size: u64,
    /// How many times the content was written (`inodes.content_version`):
    /// what derived state records it was made from (`ContentFingerprint`).
    /// Moved by the store only, on [`InodeUpdate::new_content`].
    ///
    /// [`InodeUpdate::new_content`]: crate::metadata::InodeUpdate::new_content
    #[serde(default)]
    pub content_version: u64,
    /// The mount whose source holds the content (`inodes.mount_id`):
    /// [`NATIVE_MOUNT`], or a host folder or Drive the settings mount.
    #[serde(default = "native_mount")]
    pub mount_id: u64,
    #[serde(with = "system_time_format")]
    pub atime: SystemTime,
    #[serde(with = "system_time_format")]
    pub mtime: SystemTime,
    #[serde(with = "system_time_format")]
    pub ctime: SystemTime,
    #[serde(with = "system_time_format")]
    pub crtime: SystemTime,
    /// Derived: number of directory entries pointing at this inode (files);
    /// directories report 1, as btrfs does, instead of 2 + subdirectories.
    pub nlink: u32,
    pub xattrs: HashMap<String, Vec<u8>>,
    /// Target path of a symbolic link (only for `FileKind::Symlink`).
    pub symlink_target: Option<String>,
}

/// Longest attribute name (Linux's XATTR_NAME_MAX).
pub const XATTR_NAME_MAX: usize = 255;
/// Largest attribute value (Linux's XATTR_SIZE_MAX).
pub const XATTR_VALUE_MAX: usize = 64 * 1024;
/// Most attributes one inode carries, whoever sets them: FUSE / SMB
/// (`setxattr`) or WebDAV (PROPPATCH's dead properties).
pub const XATTRS_MAX_PER_INODE: usize = 64;
/// Most bytes (names and values) of all of one inode's attributes.
pub const XATTRS_MAX_TOTAL_BYTES: usize = 256 * 1024;

/// Which limit an attribute would break ([`Inode::xattr_fits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XattrLimit {
    NameTooLong,
    ValueTooLarge,
    TooMany,
    TooLarge,
}

impl Inode {
    /// Whether setting attribute `name` to `value_len` bytes keeps this inode
    /// within the limits above; replacing a name already set does not count
    /// its old value. Every lookup, getattr, listing and PROPFIND loads all of
    /// an inode's attributes, and every change is announced to each open tab,
    /// which loads them again: FUSE capped only the name and the value, so a
    /// file could carry any number of them, past WebDAV's cap of 64
    /// (security-review-2026-10-06.md SR-20).
    pub fn xattr_fits(&self, name: &str, value_len: usize) -> Result<(), XattrLimit> {
        if name.len() > XATTR_NAME_MAX {
            return Err(XattrLimit::NameTooLong);
        }
        if value_len > XATTR_VALUE_MAX {
            return Err(XattrLimit::ValueTooLarge);
        }
        let others = self.xattrs.iter().filter(|(key, _)| key.as_str() != name);
        let (count, bytes) = others.fold((0usize, 0usize), |(count, bytes), (key, value)| {
            (count + 1, bytes + key.len() + value.len())
        });
        if count + 1 > XATTRS_MAX_PER_INODE {
            return Err(XattrLimit::TooMany);
        }
        if bytes + name.len() + value_len > XATTRS_MAX_TOTAL_BYTES {
            return Err(XattrLimit::TooLarge);
        }
        Ok(())
    }

    /// Who may set `new_uid` / `new_gid` (PA-68): the owner uid changes only by
    /// an admin; the owner may move the file to a group it belongs to
    /// (`is_member_of`), as chown(2) allows. FUSE let the owner give a file
    /// away to any uid, which the Web API never did.
    pub fn can_change_owner(
        &self,
        uid: u32,
        is_admin: bool,
        new_uid: Option<u32>,
        new_gid: Option<u32>,
        is_member_of: impl Fn(u32) -> bool,
    ) -> bool {
        if is_admin {
            return true;
        }
        if new_uid.is_some_and(|new_uid| new_uid != self.owner_uid) {
            return false;
        }
        match new_gid {
            Some(gid) if gid != self.owner_gid => self.owner_uid == uid && is_member_of(gid),
            _ => true,
        }
    }

}

mod system_time_format {
    use serde::{self, Deserializer, Serializer};
    use std::time::SystemTime;

    pub fn serialize<S>(date: &SystemTime, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let ms = date
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or(std::time::Duration::from_secs(0))
            .as_millis() as u64;
        serializer.serialize_u64(ms)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<SystemTime, D::Error>
    where
        D: Deserializer<'de>,
    {
        use serde::de::{self, MapAccess, Visitor};
        use std::fmt;

        struct SystemTimeVisitor;

        impl<'de> Visitor<'de> for SystemTimeVisitor {
            type Value = SystemTime;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a timestamp (u64) or a map with secs_since_epoch")
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(value))
            }

            fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
            where
                M: MapAccess<'de>,
            {
                let mut secs: Option<u64> = None;
                let mut nanos: Option<u32> = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key == "secs_since_epoch" {
                        secs = Some(map.next_value()?);
                    } else if key == "nanos_since_epoch" {
                        nanos = Some(map.next_value()?);
                    } else {
                        let _ = map.next_value::<de::IgnoredAny>()?;
                    }
                }
                let secs = secs.ok_or_else(|| de::Error::missing_field("secs_since_epoch"))?;
                let nanos = nanos.unwrap_or(0);
                Ok(SystemTime::UNIX_EPOCH + std::time::Duration::new(secs, nanos))
            }
        }

        deserializer.deserialize_any(SystemTimeVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare_inode() -> Inode {
        let now = SystemTime::UNIX_EPOCH;
        Inode {
            id: 2,
            parent_id: 1,
            name: "f".to_string(),
            kind: FileKind::File,
            owner_uid: 1001,
            owner_gid: 1001,
            mode: 0o644,
            acl: Acl::default(),
            file_uuid: "uuid-2".to_string(),
            size: 0,
            content_version: 0,
            mount_id: crate::inode::NATIVE_MOUNT,
            atime: now,
            mtime: now,
            ctime: now,
            crtime: now,
            nlink: 1,
            xattrs: HashMap::new(),
            symlink_target: None,
        }
    }

    /// SR-20: an inode carries at most XATTRS_MAX_PER_INODE attributes of
    /// at most XATTRS_MAX_TOTAL_BYTES in all; a name already set may be
    /// rewritten at the cap.
    #[test]
    fn attributes_are_capped_in_number_and_in_total() {
        let mut inode = bare_inode();
        assert_eq!(inode.xattr_fits(&"n".repeat(XATTR_NAME_MAX + 1), 1), Err(XattrLimit::NameTooLong));
        assert_eq!(inode.xattr_fits("user.v", XATTR_VALUE_MAX + 1), Err(XattrLimit::ValueTooLarge));

        for n in 0..XATTRS_MAX_PER_INODE {
            let name = format!("user.p{n}");
            inode.xattr_fits(&name, 1).unwrap();
            inode.xattrs.insert(name, vec![b'v']);
        }
        assert_eq!(inode.xattr_fits("user.one-more", 1), Err(XattrLimit::TooMany));
        assert_eq!(inode.xattr_fits("user.p0", 2), Ok(()), "a rewrite at the cap");

        let mut inode = bare_inode();
        let per_value = XATTR_VALUE_MAX;
        let mut n = 0;
        while inode.xattr_fits(&format!("user.big{n}"), per_value).is_ok() {
            inode.xattrs.insert(format!("user.big{n}"), vec![0; per_value]);
            n += 1;
        }
        assert_eq!(n, XATTRS_MAX_TOTAL_BYTES / (per_value + 1), "stopped by the total");
        assert_eq!(inode.xattr_fits(&format!("user.big{n}"), per_value), Err(XattrLimit::TooLarge));
        // Shrinking a value already there is always fine.
        assert_eq!(inode.xattr_fits("user.big0", 1), Ok(()));
    }
}
