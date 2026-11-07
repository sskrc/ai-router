//! What an ACL entry grants: the permissions a storage backend's `acl` gives
//! a uid ([`crate::config::BackendConfig::acl`]).

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub enum Permission {
    Read,
    Write,
    Delete,
    Admin,   // Change Permissions
    Execute, // Traversal / Execution
}
