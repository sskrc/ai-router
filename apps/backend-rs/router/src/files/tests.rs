//! The work directory and the memo: what is at work only while its request is, what is refused, and what is
//! remembered of the results.

use super::*;
use serde_json::json;
use crate::db::test_dir;

struct Fixture {
    store: FileStore,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture_with(config: FilesConfig) -> Fixture {
    let dir = test_dir();
    let store = FileStore::open(Db::open_in_memory(), dir.join("files"), config).unwrap();
    Fixture { store, dir }
}

fn fixture() -> Fixture {
    fixture_with(FilesConfig::default())
}

fn remembering() -> Policy {
    Policy::parse(r#"{"memo": true}"#).unwrap()
}

fn temp_files(f: &Fixture) -> usize {
    std::fs::read_dir(f.dir.join("files").join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

/// A spool for what `token`'s request brings to work on, its place taken.
async fn spool_for(store: &FileStore, token: &str) -> std::result::Result<Spool, FileError> {
    let place = store.begin(token)?;
    store.spool_under(&place, u64::MAX).await
}

/// What is being received is counted by token and in all (RS-8): one token cannot have more than
/// `uploads_per_token` files coming at once, all the callers together cannot have more than `spool_mb`
/// in the work directory, and a place is given back when the file is dropped.
#[tokio::test]
async fn files_being_received_are_limited_by_token_and_in_all() {
    let config = FilesConfig { max_file_mb: 1, memo_mb: 1, uploads_per_token: 2, spool_mb: Some(1), ..FilesConfig::default() };
    let f = fixture_with(config);
    let a = spool_for(&f.store, "t1").await.unwrap();
    let b = spool_for(&f.store, "t1").await.unwrap();
    assert!(matches!(spool_for(&f.store, "t1").await, Err(FileError::Busy)), "a third for the same token");
    let mut other = spool_for(&f.store, "t2").await.expect("another token is not held back by the first");
    // A file dropped gives its place back.
    drop(a);
    let c = spool_for(&f.store, "t1").await.expect("the place came back");
    drop((b, c));
    // The room in all: two tokens each writing most of a megabyte cannot both.
    other.write(&vec![1u8; 600_000]).await.unwrap();
    let mut second = spool_for(&f.store, "t3").await.unwrap();
    let refused = second.write(&vec![2u8; 600_000]).await;
    assert!(matches!(refused, Err(FileError::Busy)), "{refused:?}");
    drop(second);
    // What was written is given back with the file: the room is there again.
    drop(other);
    let mut third = spool_for(&f.store, "t3").await.unwrap();
    third.write(&vec![3u8; 600_000]).await.unwrap();
    // A file received whole still counts until it is dropped.
    let whole = third.finish().await.unwrap();
    let mut fourth = spool_for(&f.store, "t4").await.unwrap();
    assert!(matches!(fourth.write(&vec![4u8; 600_000]).await, Err(FileError::Busy)));
    drop(whole);
    assert_eq!(std::fs::read_dir(f.store.tmp_dir()).map(|dir| dir.count()).unwrap_or(0), 1, "only the fourth's file is left");
}

/// One token takes no more than its share of what is being received (`spool_mb_per_token`), whether or
/// not it may have jobs: with its share taken, another token's first bytes still come in, and what it held is
/// given back when its files go (chat-product-split-v1b-2026-11-08.md).
#[tokio::test]
async fn one_token_takes_no_more_than_its_share() {
    let mb = 1usize << 20;
    // The share is a quarter of the room in all, and one file of the largest size: 1 MiB of 4.
    let config = FilesConfig { max_file_mb: 1, memo_mb: 1, uploads_per_token: 4, spool_mb: Some(4), ..FilesConfig::default() };
    let f = fixture_with(config);
    let (mut one, mut two) = (spool_for(&f.store, "index").await.unwrap(), spool_for(&f.store, "index").await.unwrap());
    one.write(&vec![1u8; mb / 2]).await.unwrap();
    two.write(&vec![2u8; mb / 2]).await.unwrap();
    assert!(matches!(two.write(b"x").await, Err(FileError::Busy)), "the token's share, its calls together");
    let mut theirs = spool_for(&f.store, "app").await.unwrap();
    theirs.write(b"z").await.expect("another token's first byte comes in while the first holds all its share");
    theirs.write(&vec![3u8; mb - 1]).await.expect("and its own share");
    drop((one, two));
    let mut again = spool_for(&f.store, "index").await.unwrap();
    again.write(&vec![4u8; mb / 2]).await.expect("what the first held was given back");
}

/// A file past the one-file limit, or past the room the request has left, is `TooLarge`, and goes.
#[tokio::test]
async fn a_file_past_the_limit_is_too_large_and_goes() {
    let f = fixture_with(FilesConfig { max_file_mb: 1, ..FilesConfig::default() });
    let mut spool = f.store.spool(u64::MAX).await.unwrap();
    assert!(matches!(spool.write(&vec![0u8; 1 << 20]).await, Ok(())));
    assert!(matches!(spool.write(b"x").await, Err(FileError::TooLarge)));
    drop(spool);
    let mut short = f.store.spool(10).await.unwrap();
    assert!(matches!(short.write(&[0u8; 11]).await, Err(FileError::TooLarge)), "past the room the request has left");
    drop(short);
    assert_eq!(temp_files(&f), 0);
}

/// What was made from a file's content is remembered for the token that had it made, and only when its
/// policy says so.
#[tokio::test]
async fn what_was_made_from_a_content_is_remembered_for_its_holder() {
    let f = fixture();
    let policy = remembering();
    let note = json!({"text": "こんにちは", "language": "ja"});
    assert!(f.store.memo_get("t1", "transcription", "abc:row").await.is_none());
    f.store.memo_put("t1", &policy, "transcription", "abc:row", &note).await;
    assert_eq!(f.store.memo_get("t1", "transcription", "abc:row").await, Some(note.clone()));
    assert!(f.store.memo_get("t2", "transcription", "abc:row").await.is_none(), "another holder's content is not one the first's note answers");
    assert!(f.store.memo_get("t1", "ocr", "abc:row").await.is_none(), "another kind of work");
    f.store.memo_put("t3", &Policy::default(), "transcription", "k", &note).await;
    assert!(f.store.memo_get("t3", "transcription", "k").await.is_none(), "no memo in the policy, no notes");
    // A note too large to keep is not kept.
    f.store.memo_put("t1", &policy, "transcription", "huge", &json!({"text": "x".repeat(MEMO_MAX_BYTES)})).await;
    assert!(f.store.memo_get("t1", "transcription", "huge").await.is_none());
    // Its time runs out.
    f.store.memo_put("t1", &policy, "transcription", "short", &note).await;
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_some());
    f.store.db.run(|db| db.with(|conn| Ok(conn.execute("UPDATE memos SET expires_at = 1", [])?))).await.unwrap();
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_none());
    assert!(f.store.sweep().await > 0);
    assert!(f.store.db.run(|db| db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM memos", [], |row| row.get::<_, i64>(0))?))).await.unwrap() == 0);
}

/// A note is kept for the time the operator's file says.
#[tokio::test]
async fn a_note_is_kept_for_the_configured_time() {
    let f = fixture_with(FilesConfig { memo_ttl_seconds: 7, ..FilesConfig::default() });
    f.store.memo_put("t1", &remembering(), "ocr", "k", &json!({"text": "a"})).await;
    let (created, expires): (i64, i64) = f.store.db.run(|db| db.with(|conn| Ok(conn.query_row("SELECT created_at, expires_at FROM memos", [], |row| Ok((row.get(0)?, row.get(1)?)))?))).await.unwrap();
    assert_eq!(expires - created, 7000);
}

/// Past the notes' limit the oldest are forgotten.
#[tokio::test]
async fn past_the_notes_limit_the_oldest_are_forgotten() {
    let f = fixture_with(FilesConfig { max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() });
    let policy = remembering();
    let big = |n: usize| json!({"text": "y".repeat(400 * 1024), "n": n});
    for n in 0..3 {
        f.store.memo_put("t1", &policy, "transcription", &format!("k{n}"), &big(n)).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(f.store.memo_get("t1", "transcription", "k0").await.is_none(), "the oldest was forgotten");
    assert!(f.store.memo_get("t1", "transcription", "k1").await.is_some());
    assert!(f.store.memo_get("t1", "transcription", "k2").await.is_some());
}

/// A run that was killed leaves temporary files, and an earlier router's `blobs/` with callers' files in it:
/// the next start removes both (the router holds no file of a caller's).
#[tokio::test]
async fn a_start_removes_what_a_killed_run_left() {
    let f = fixture();
    std::fs::write(f.store.temp_path().unwrap(), "half a file").unwrap();
    let stray = f.dir.join("files").join("blobs").join("ab");
    std::fs::create_dir_all(&stray).unwrap();
    std::fs::write(stray.join("ab0000"), "a caller's file from an earlier router").unwrap();
    assert_eq!(temp_files(&f), 1);
    FileStore::open(f.store.db.clone(), f.dir.join("files"), FilesConfig::default()).unwrap();
    assert_eq!(temp_files(&f), 0);
    assert!(!f.dir.join("files").join("blobs").exists());
}

/// The one thing a request leaves in the work directory when it is over is nothing: a file received and then
/// dropped is gone, and so is the place it held.
#[tokio::test]
async fn a_file_received_and_dropped_leaves_nothing() {
    let f = fixture();
    let place = f.store.begin("t1").unwrap();
    let mut spool = f.store.spool_under(&place, u64::MAX).await.unwrap();
    spool.write(b"RIFF....WAVE").await.unwrap();
    let whole = spool.finish().await.unwrap();
    assert_eq!(temp_files(&f), 1);
    assert_eq!(whole.bytes, 12);
    drop((whole, place));
    assert_eq!(temp_files(&f), 0);
    assert!(f.store.begin("t1").is_ok(), "the place was given back");
}

#[test]
fn a_name_is_shown_without_its_path_or_control_characters() {
    assert_eq!(clean_name("../../etc/passwd"), "passwd");
    assert_eq!(clean_name("C:\\Users\\me\\talk.wav"), "talk.wav");
    assert_eq!(clean_name("a\nb\u{7}.png"), "ab.png");
    assert_eq!(clean_name(""), "file");
    assert_eq!(clean_name(".."), "file");
    assert_eq!(clean_name("/"), "file");
    assert_eq!(clean_name(&"あ".repeat(500)).chars().count(), NAME_MAX_CHARS);
}
