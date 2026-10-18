use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// One row of the audit log, the same shape from every entrance
/// (architecture-review-2026-10-16.md 段 S5).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: Option<i64>,
    pub timestamp: SystemTime,
    /// Where it came in (`web`, `share`, `webdav`, `wopi`, `editor`,
    /// `chat`, `conversion`, `upscale`, `mount`), or the job that wrote it
    /// (`index`).
    pub source: String,
    pub action: String,
    /// Whose rights it used, and whose log shows it: a share's creator for
    /// its visitor, a file's owner for a job's row about the file.
    pub authority_uid: u32,
    /// Who did it, when someone with an account did (not a share's visitor,
    /// not a job).
    pub actor_uid: Option<u32>,
    pub actor_gid: Option<u32>,
    pub ino: Option<u64>,
    pub full_path: String,
    /// 0 for success, or the errno.
    pub status: i32,
    pub detail: Option<String>,
}

/// The owner of audit rows no user is behind (a job's run on a file that is
/// gone, a worker's own failure). uid 0 is an admin, and no one logs in as
/// it (SR-8), so these rows reach admins only.
pub const SYSTEM_UID: u32 = 0;

impl AuditEntry {
    /// `action` through `source` on `full_path`, done by `uid` with its own
    /// rights.
    pub fn by(uid: u32, source: &str, action: &str, full_path: impl Into<String>) -> Self {
        Self {
            id: None,
            timestamp: SystemTime::now(),
            source: source.to_string(),
            action: action.to_string(),
            authority_uid: uid,
            actor_uid: Some(uid),
            actor_gid: None,
            ino: None,
            full_path: full_path.into(),
            status: 0,
            detail: None,
        }
    }

    /// A row in `uid`'s log that nobody with an account is behind: a job's,
    /// or a share's visitor's.
    pub fn on_behalf_of(uid: u32, source: &str, action: &str, full_path: impl Into<String>) -> Self {
        Self { actor_uid: None, ..Self::by(uid, source, action, full_path) }
    }

    pub fn gid(mut self, gid: u32) -> Self {
        self.actor_gid = Some(gid);
        self
    }

    pub fn ino(mut self, ino: u64) -> Self {
        self.ino = Some(ino);
        self
    }

    pub fn status(mut self, status: i32) -> Self {
        self.status = status;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Which FUSE operations are written to `audit_logs`.
///
/// `Write` (default) records operations that change the tree or content
/// (create / mkdir / unlink / rename / write / setattr / xattr ...). `All`
/// additionally records read-side operations (lookup / open for read /
/// read / access), which on a busy mount means one row per syscall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum AuditLevel {
    Off = 0,
    #[default]
    Write = 1,
    All = 2,
}

/// Process-wide, live-switchable audit level. The FUSE layer reads it on every
/// audited call (one relaxed atomic load); the config API writes it when an
/// admin changes the setting, so no restart is needed.
#[derive(Debug)]
pub struct AuditLevelHandle(std::sync::atomic::AtomicU8);

impl AuditLevelHandle {
    pub fn new(level: AuditLevel) -> Self {
        Self(std::sync::atomic::AtomicU8::new(level as u8))
    }

    pub fn get(&self) -> AuditLevel {
        match self.0.load(std::sync::atomic::Ordering::Relaxed) {
            0 => AuditLevel::Off,
            2 => AuditLevel::All,
            _ => AuditLevel::Write,
        }
    }

    pub fn set(&self, level: AuditLevel) {
        self.0
            .store(level as u8, std::sync::atomic::Ordering::Relaxed);
    }
}

impl AuditLevel {
    /// Parse the setting value (`off` / `write` / `all`; `write-only` and
    /// `writes` are accepted as aliases of `write`). Unknown values map to
    /// the default so a typo in an env file never disables the audit trail.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" | "0" => AuditLevel::Off,
            "all" | "read" | "reads" | "full" => AuditLevel::All,
            _ => AuditLevel::Write,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AuditLevel::Off => "off",
            AuditLevel::Write => "write",
            AuditLevel::All => "all",
        }
    }

    pub fn logs_writes(self) -> bool {
        self != AuditLevel::Off
    }

    pub fn logs_reads(self) -> bool {
        self == AuditLevel::All
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_level_parses_aliases_and_defaults_to_write() {
        assert_eq!(AuditLevel::parse("off"), AuditLevel::Off);
        assert_eq!(AuditLevel::parse("ALL"), AuditLevel::All);
        assert_eq!(AuditLevel::parse("write-only"), AuditLevel::Write);
        assert_eq!(AuditLevel::parse("garbage"), AuditLevel::Write);
        assert_eq!(AuditLevel::default(), AuditLevel::Write);
    }

    #[test]
    fn audit_level_handle_switches_live() {
        let handle = AuditLevelHandle::new(AuditLevel::Write);
        assert!(handle.get().logs_writes());
        assert!(!handle.get().logs_reads());
        handle.set(AuditLevel::All);
        assert!(handle.get().logs_reads());
        handle.set(AuditLevel::Off);
        assert!(!handle.get().logs_writes());
        assert_eq!(handle.get().as_str(), "off");
    }
}
