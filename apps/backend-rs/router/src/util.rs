use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch: what the database and the answers carry.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}
