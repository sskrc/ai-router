//! A file read to a cap (the copy's source is `read_capped_path` of
//! `core/src/util.rs` of AI-Router's `ai-router-core`; the rest of that file is
//! an app's passwords, cookies and pages, which the chat has none of).

/// A whole file that is at most `cap` bytes, or `Err` naming its size. The
/// length is checked on the open handle before any allocation, and the read
/// itself stops at `cap + 1`, so a file that is larger than it says -- or
/// still growing -- cannot make the process allocate more than the cap.
/// (Reading first and comparing afterwards is how a single video handed to
/// `run_code` could take the whole process down.)
pub async fn read_capped_path(path: &std::path::Path, cap: u64) -> Result<Vec<u8>, String> {
    use tokio::io::AsyncReadExt as _;
    let file = tokio::fs::File::open(path).await.map_err(|e| e.to_string())?;
    let len = file.metadata().await.map_err(|e| e.to_string())?.len();
    let too_large = |size: u64| format!("ファイルが大きすぎます ({size} bytes、上限 {cap} bytes)");
    if len > cap {
        return Err(too_large(len));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > cap {
        return Err(too_large(bytes.len() as u64));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of the cap reads whole; one past it is refused by its size, before
    /// anything is read.
    #[tokio::test]
    async fn a_file_is_read_whole_only_up_to_its_cap() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-read-capped").unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, b"0123456789").unwrap();
        assert_eq!(read_capped_path(&path, 10).await.unwrap(), b"0123456789");
        let refused = read_capped_path(&path, 9).await.unwrap_err();
        assert!(refused.contains("10 bytes") && refused.contains("上限 9 bytes"), "{refused}");
        assert!(read_capped_path(&dir.path().join("missing"), 10).await.is_err());
    }
}
