use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch: what the database and the answers carry.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Random bytes in hex: the ids the server makes (a token's, a turn's, a file's).
pub fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buffer = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buffer);
    hex::encode(buffer)
}
